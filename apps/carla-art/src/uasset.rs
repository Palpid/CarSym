//! A bounds-checked reader for the parts of an Unreal Engine 4 package that
//! the converter needs: the summary, the name, import and export tables, and
//! tagged properties. It handles the uncooked editor packages of the CARLA
//! tarball (legacy header, `FileVersionUE4` 504 to 522). Nothing here panics on
//! damaged input: every read is checked and every count is bounded.

use std::collections::BTreeMap;

pub const PACKAGE_TAG: u32 = 0x9e2a_83c1;
const FILTER_EDITOR_ONLY: u32 = 0x8000_0000;

pub const MAX_NAMES: usize = 1 << 20;
pub const MAX_IMPORTS: usize = 1 << 20;
pub const MAX_EXPORTS: usize = 1 << 20;
pub const MAX_HEADER: usize = 64 << 20;
const MAX_DEPTH: u32 = 8;
const MAX_ARRAY: usize = 1 << 16;
const MAX_PROPERTIES: usize = 1 << 16;
const MAX_STRING: usize = 1 << 16;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PackageError {
    #[error("the package ends too early")]
    Truncated,
    #[error("not an Unreal package (bad tag)")]
    NotAPackage,
    #[error("unsupported package version {0}")]
    Version(i32),
    #[error("a table is out of range: {0}")]
    Table(&'static str),
    #[error("a count is above the limit: {0}")]
    Limit(&'static str),
    #[error("a name index is out of range")]
    NameIndex,
    #[error("a string is damaged")]
    Text,
    #[error("the properties are damaged: {0}")]
    Property(&'static str),
}

/// The fixed prefix of the file that says where the tables are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub file_version: i32,
    pub total_header_size: usize,
    pub package_flags: u32,
    pub name_count: usize,
    pub name_offset: usize,
    pub export_count: usize,
    pub export_offset: usize,
    pub import_count: usize,
    pub import_offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub class_package: String,
    pub class_name: String,
    /// Package index of the outer object (negative: an import).
    pub outer: i32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    /// Package index of the class (negative: an import).
    pub class_index: i32,
    /// Package index of the super class or struct (0 for an ordinary object).
    pub super_index: i32,
    /// Package index of the archetype (the template object this export copies
    /// its defaults from; negative: an import, positive: an export, 0: none).
    pub template: i32,
    pub outer: i32,
    pub name: String,
    pub serial_size: usize,
    pub serial_offset: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    pub summary: Summary,
    pub names: Vec<String>,
    pub imports: Vec<Import>,
    pub exports: Vec<Export>,
}

pub(crate) struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn at(data: &'a [u8], pos: usize) -> Self {
        Self { data, pos }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], PackageError> {
        let end = self.pos.checked_add(n).ok_or(PackageError::Truncated)?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or(PackageError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn i32(&mut self) -> Result<i32, PackageError> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u32(&mut self) -> Result<u32, PackageError> {
        self.i32().map(|v| v as u32)
    }

    fn i64(&mut self) -> Result<i64, PackageError> {
        let b = self.take(8)?;
        Ok(i64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn f32(&mut self) -> Result<f32, PackageError> {
        self.u32().map(f32::from_bits)
    }

    fn u8(&mut self) -> Result<u8, PackageError> {
        Ok(self.take(1)?[0])
    }

    fn count(&mut self, limit: usize, what: &'static str) -> Result<usize, PackageError> {
        let n = self.i32()?;
        usize::try_from(n)
            .ok()
            .filter(|&n| n <= limit)
            .ok_or(PackageError::Limit(what))
    }

    fn offset(&mut self, what: &'static str) -> Result<usize, PackageError> {
        usize::try_from(self.i32()?).map_err(|_| PackageError::Table(what))
    }

    /// An Unreal string: length (negative for UTF-16), characters, NUL.
    fn string(&mut self) -> Result<String, PackageError> {
        let n = self.i32()?;
        if n == 0 {
            return Ok(String::new());
        }
        let length = usize::try_from(n.unsigned_abs()).map_err(|_| PackageError::Text)?;
        if length > MAX_STRING {
            return Err(PackageError::Limit("string"));
        }
        if n > 0 {
            let bytes = self.take(length)?;
            let text = bytes.strip_suffix(&[0]).ok_or(PackageError::Text)?;
            Ok(text.iter().map(|&b| char::from(b)).collect())
        } else {
            let bytes = self.take(length * 2)?;
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            let units = units.strip_suffix(&[0]).ok_or(PackageError::Text)?;
            Ok(String::from_utf16_lossy(units))
        }
    }
}

impl Summary {
    pub fn parse(data: &[u8]) -> Result<Self, PackageError> {
        let mut r = Reader::at(data, 0);
        if r.u32()? != PACKAGE_TAG {
            return Err(PackageError::NotAPackage);
        }
        let legacy = r.i32()?;
        if !(-8..=-5).contains(&legacy) {
            return Err(PackageError::Version(legacy));
        }
        if legacy != -4 {
            r.i32()?; // legacy UE3 version
        }
        let file_version = r.i32()?;
        if legacy <= -8 {
            r.i32()?; // UE5 file version
        }
        // Licensee version, then the custom versions (GUID + version each).
        r.i32()?;
        let custom = r.count(1 << 12, "custom versions")?;
        r.take(custom * 20)?;
        // Versions below 516 lack the localization id and the later fields
        // this reader relies on.
        if !(504..=1000).contains(&file_version) {
            return Err(PackageError::Version(file_version));
        }
        let total_header_size = r.offset("header size")?;
        r.string()?; // folder name
        let package_flags = r.u32()?;
        let name_count = r.count(MAX_NAMES, "names")?;
        let name_offset = r.offset("names")?;
        if package_flags & FILTER_EDITOR_ONLY == 0 && file_version >= 516 {
            r.string()?; // localization id
        }
        if file_version >= 459 {
            r.i32()?; // gatherable text data count
            r.i32()?; // gatherable text data offset
        }
        let export_count = r.count(MAX_EXPORTS, "exports")?;
        let export_offset = r.offset("exports")?;
        let import_count = r.count(MAX_IMPORTS, "imports")?;
        let import_offset = r.offset("imports")?;
        Ok(Self {
            file_version,
            total_header_size,
            package_flags,
            name_count,
            name_offset,
            export_count,
            export_offset,
            import_count,
            import_offset,
        })
    }
}

impl Package {
    /// Parses the tables from `data`, which must hold at least the first
    /// `total_header_size` bytes of the file.
    pub fn parse(data: &[u8]) -> Result<Self, PackageError> {
        let summary = Summary::parse(data)?;
        let mut r = Reader::at(data, summary.name_offset);
        let mut names = Vec::with_capacity(summary.name_count.min(1 << 16));
        for _ in 0..summary.name_count {
            names.push(r.string()?);
            if summary.file_version >= 504 {
                r.take(4)?; // case-insensitive and case-preserving hashes
            }
        }
        let fname = |r: &mut Reader| -> Result<String, PackageError> {
            let index = usize::try_from(r.i32()?).map_err(|_| PackageError::NameIndex)?;
            let number = r.i32()?;
            let base = names.get(index).ok_or(PackageError::NameIndex)?;
            Ok(if number > 0 {
                format!("{base}_{}", number - 1)
            } else {
                base.clone()
            })
        };
        let mut r = Reader::at(data, summary.import_offset);
        let mut imports = Vec::with_capacity(summary.import_count.min(1 << 16));
        for _ in 0..summary.import_count {
            let class_package = fname(&mut r)?;
            let class_name = fname(&mut r)?;
            let outer = r.i32()?;
            let name = fname(&mut r)?;
            if summary.file_version >= 520 {
                r.take(8)?; // package name of a non-outer import
            }
            imports.push(Import {
                class_package,
                class_name,
                outer,
                name,
            });
        }
        let mut r = Reader::at(data, summary.export_offset);
        let mut exports = Vec::with_capacity(summary.export_count.min(1 << 16));
        for _ in 0..summary.export_count {
            let class_index = r.i32()?;
            let super_index = r.i32()?;
            let template = if summary.file_version >= 508 {
                r.i32()?
            } else {
                0
            };
            let outer = r.i32()?;
            let name = fname(&mut r)?;
            r.u32()?; // object flags
            let serial_size = usize::try_from(r.i64()?).map_err(|_| PackageError::Table("size"))?;
            let serial_offset =
                usize::try_from(r.i64()?).map_err(|_| PackageError::Table("offset"))?;
            // forced export, not for client, not for server, package guid,
            // package flags, not always loaded, is asset, dependency indexes.
            r.take(12 + 16 + 4 + 4 + 4 + 20)?;
            exports.push(Export {
                class_index,
                super_index,
                template,
                outer,
                name,
                serial_size,
                serial_offset,
            });
        }
        Ok(Self {
            summary,
            names,
            imports,
            exports,
        })
    }

    /// The import for a negative package index.
    pub fn import(&self, index: i32) -> Option<&Import> {
        let slot = usize::try_from(index.checked_neg()?.checked_sub(1)?).ok()?;
        self.imports.get(slot)
    }

    /// The export for a positive package index.
    pub fn export(&self, index: i32) -> Option<&Export> {
        let slot = usize::try_from(index.checked_sub(1)?).ok()?;
        self.exports.get(slot)
    }

    /// Class name of an export (the imported class it points to).
    pub fn export_class(&self, export: &Export) -> Option<&str> {
        self.import(export.class_index).map(|i| i.name.as_str())
    }

    /// The package an import lives in: follows `outer` until an import whose
    /// class is `Package`. Bounded, so a cycle ends in `None`.
    pub fn import_package(&self, index: i32) -> Option<&str> {
        let mut current = index;
        for _ in 0..16 {
            let import = self.import(current)?;
            if import.class_name == "Package" {
                return Some(&import.name);
            }
            current = import.outer;
        }
        None
    }

    /// The end of the export data; where bulk payloads start.
    pub fn exports_end(&self) -> usize {
        self.exports
            .iter()
            .map(|e| e.serial_offset.saturating_add(e.serial_size))
            .max()
            .unwrap_or(0)
    }
}

/// A property value, as far as the converter reads it.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Name(String),
    Text(String),
    /// A package index (negative: import, positive: export, 0: null).
    Object(i32),
    Color([f32; 4]),
    /// An `FVector` (centimetres in the editor frame).
    Vector([f64; 3]),
    /// An `FRotator`: pitch, yaw, roll in degrees.
    Rotator([f64; 3]),
    /// An `FQuat`: x, y, z, w.
    Quat([f64; 4]),
    Struct(Properties),
    Array(Vec<Value>),
    /// Present but not read.
    Other,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Properties(pub Vec<(String, Value)>);

impl Properties {
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    pub fn object(&self, name: &str) -> Option<i32> {
        match self.get(name)? {
            Value::Object(i) => Some(*i),
            _ => None,
        }
    }

    pub fn float(&self, name: &str) -> Option<f64> {
        match self.get(name)? {
            Value::Float(f) => Some(*f),
            Value::Int(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub fn int(&self, name: &str) -> Option<i64> {
        match self.get(name)? {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn boolean(&self, name: &str) -> Option<bool> {
        match self.get(name)? {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn vector(&self, name: &str) -> Option<[f64; 3]> {
        match self.get(name)? {
            Value::Vector(v) => Some(*v),
            _ => None,
        }
    }

    pub fn rotator(&self, name: &str) -> Option<[f64; 3]> {
        match self.get(name)? {
            Value::Rotator(v) => Some(*v),
            _ => None,
        }
    }

    pub fn quat(&self, name: &str) -> Option<[f64; 4]> {
        match self.get(name)? {
            Value::Quat(v) => Some(*v),
            _ => None,
        }
    }

    pub fn name(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            Value::Name(s) | Value::Text(s) => Some(s),
            _ => None,
        }
    }

    pub fn structure(&self, name: &str) -> Option<&Properties> {
        match self.get(name)? {
            Value::Struct(p) => Some(p),
            _ => None,
        }
    }

    pub fn array(&self, name: &str) -> &[Value] {
        match self.get(name) {
            Some(Value::Array(items)) => items,
            _ => &[],
        }
    }
}

/// Native struct sizes: serialised as raw bytes, without property tags.
fn native_size(struct_name: &str) -> Option<usize> {
    match struct_name {
        "Guid" | "LinearColor" | "Quat" | "Vector4" | "Plane" => Some(16),
        "Color" => Some(4),
        "Vector" | "Rotator" => Some(12),
        "Vector2D" => Some(8),
        "IntPoint" => Some(8),
        _ => None,
    }
}

/// `N` floats stored as 32-bit (`4 * N` bytes) or 64-bit (`8 * N` bytes) values;
/// any other size is not read.
fn floats<const N: usize>(r: &mut Reader, size: usize) -> Result<Option<[f64; N]>, PackageError> {
    let mut out = [0f64; N];
    if size == 4 * N {
        for v in &mut out {
            *v = f64::from(r.f32()?);
        }
    } else if size == 8 * N {
        for v in &mut out {
            *v = f64::from_bits(r.i64()? as u64);
        }
    } else {
        return Ok(None);
    }
    Ok(Some(out))
}

pub struct PropertyReader<'a> {
    names: &'a [String],
    version: i32,
    data: &'a [u8],
    budget: usize,
}

impl<'a> PropertyReader<'a> {
    pub fn new(package: &'a Package, data: &'a [u8]) -> Self {
        Self {
            names: &package.names,
            version: package.summary.file_version,
            data,
            budget: MAX_PROPERTIES,
        }
    }

    fn fname(&self, r: &mut Reader) -> Result<&'a str, PackageError> {
        let index = usize::try_from(r.i32()?).map_err(|_| PackageError::NameIndex)?;
        r.i32()?;
        self.names
            .get(index)
            .map(String::as_str)
            .ok_or(PackageError::NameIndex)
    }

    /// Reads the tagged properties that start at `start` and end before
    /// `limit`; stops at the `None` terminator. Returns them and the offset
    /// after the terminator.
    pub fn read(
        &mut self,
        start: usize,
        limit: usize,
    ) -> Result<(Properties, usize), PackageError> {
        self.read_at(start, limit.min(self.data.len()), 0)
    }

    fn read_at(
        &mut self,
        start: usize,
        limit: usize,
        depth: u32,
    ) -> Result<(Properties, usize), PackageError> {
        if depth > MAX_DEPTH {
            return Err(PackageError::Property("nesting too deep"));
        }
        let window = &self.data[..limit.min(self.data.len())];
        let mut r = Reader::at(window, start);
        let mut out = Vec::new();
        loop {
            self.budget = self
                .budget
                .checked_sub(1)
                .ok_or(PackageError::Limit("properties"))?;
            let name = self.fname(&mut r)?;
            if name == "None" {
                return Ok((Properties(out), r.pos));
            }
            let kind = self.fname(&mut r)?;
            let size = usize::try_from(r.i32()?).map_err(|_| PackageError::Property("size"))?;
            r.i32()?; // array index
            let mut extra: Option<&str> = None;
            let mut flag = false;
            match kind {
                "StructProperty" => {
                    extra = Some(self.fname(&mut r)?);
                    if self.version >= 441 {
                        r.take(16)?;
                    }
                }
                "BoolProperty" => flag = r.u8()? != 0,
                "ByteProperty" | "EnumProperty" | "ArrayProperty" | "SetProperty" => {
                    extra = Some(self.fname(&mut r)?);
                }
                "MapProperty" => {
                    self.fname(&mut r)?;
                    self.fname(&mut r)?;
                }
                _ => {}
            }
            if self.version >= 503 && r.u8()? != 0 {
                r.take(16)?;
            }
            let value_start = r.pos;
            let value_end = value_start
                .checked_add(size)
                .filter(|&end| end <= window.len())
                .ok_or(PackageError::Property("value past the end"))?;
            let value = self.value(window, kind, extra, flag, value_start, size, depth)?;
            out.push((name.to_string(), value));
            r.pos = value_end;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn value(
        &mut self,
        window: &[u8],
        kind: &str,
        extra: Option<&str>,
        flag: bool,
        start: usize,
        size: usize,
        depth: u32,
    ) -> Result<Value, PackageError> {
        let end = start + size;
        let mut r = Reader::at(&window[..end], start);
        Ok(match kind {
            "BoolProperty" => Value::Bool(flag),
            "ObjectProperty" if size >= 4 => Value::Object(r.i32()?),
            "IntProperty" if size >= 4 => Value::Int(i64::from(r.i32()?)),
            "UInt32Property" if size >= 4 => Value::Int(i64::from(r.u32()?)),
            "Int64Property" if size >= 8 => Value::Int(r.i64()?),
            "FloatProperty" if size >= 4 => Value::Float(f64::from(r.f32()?)),
            "DoubleProperty" if size >= 8 => Value::Float(f64::from_bits(r.i64()? as u64)),
            "NameProperty" | "EnumProperty" if size >= 8 => Value::Name(self.fname(&mut r)?.into()),
            "ByteProperty" if size == 1 => Value::Int(i64::from(r.u8()?)),
            "ByteProperty" if size >= 8 => Value::Name(self.fname(&mut r)?.into()),
            "StrProperty" => Value::Text(r.string()?),
            "StructProperty" => match extra {
                Some("LinearColor") if size >= 16 => {
                    Value::Color([r.f32()?, r.f32()?, r.f32()?, r.f32()?])
                }
                Some(kind @ ("Vector" | "Rotator")) => match floats::<3>(&mut r, size)? {
                    Some(v) if kind == "Vector" => Value::Vector(v),
                    Some(v) => Value::Rotator(v),
                    None => Value::Other,
                },
                Some("Quat") => floats::<4>(&mut r, size)?.map_or(Value::Other, Value::Quat),
                Some(native) if native_size(native).is_some() => Value::Other,
                _ => match self.read_at(start, end, depth + 1) {
                    Ok((props, _)) => Value::Struct(props),
                    Err(PackageError::Limit(what)) => return Err(PackageError::Limit(what)),
                    // Some structs (material inputs) have their own binary form.
                    Err(_) => Value::Other,
                },
            },
            "ArrayProperty" => match self.array(&mut r, extra, end, depth) {
                Err(PackageError::Limit(what)) => return Err(PackageError::Limit(what)),
                Err(_) => Value::Other,
                Ok(value) => value,
            },
            _ => Value::Other,
        })
    }

    fn array(
        &mut self,
        r: &mut Reader,
        inner: Option<&str>,
        end: usize,
        depth: u32,
    ) -> Result<Value, PackageError> {
        let count = r.count(MAX_ARRAY, "array")?;
        let fixed = match inner {
            Some("ObjectProperty" | "IntProperty" | "FloatProperty" | "UInt32Property") => Some(4),
            Some("NameProperty") => Some(8),
            _ => None,
        };
        let mut items = Vec::with_capacity(count.min(1024));
        if let Some(width) = fixed {
            let needed = count
                .checked_mul(width)
                .ok_or(PackageError::Limit("array"))?;
            if r.pos.checked_add(needed).is_none_or(|e| e > end) {
                return Err(PackageError::Property("array past the end"));
            }
            for _ in 0..count {
                items.push(match inner {
                    Some("ObjectProperty") => Value::Object(r.i32()?),
                    Some("IntProperty") => Value::Int(i64::from(r.i32()?)),
                    Some("UInt32Property") => Value::Int(i64::from(r.u32()?)),
                    Some("FloatProperty") => Value::Float(f64::from(r.f32()?)),
                    _ => Value::Name(self.fname(r)?.into()),
                });
            }
            return Ok(Value::Array(items));
        }
        if inner != Some("StructProperty") || count == 0 {
            return Ok(Value::Other);
        }
        // Tag shared by all elements: name, type, size, index, struct name, guid, flag.
        self.fname(r)?;
        self.fname(r)?;
        r.i32()?;
        r.i32()?;
        let struct_name = self.fname(r)?;
        if self.version >= 441 {
            r.take(16)?;
        }
        if self.version >= 503 {
            r.u8()?;
        }
        if let Some(width) = native_size(struct_name) {
            if r.pos.checked_add(width * count).is_none_or(|e| e > end) {
                return Err(PackageError::Property("array past the end"));
            }
            r.pos += width * count;
            return Ok(Value::Other);
        }
        for _ in 0..count {
            let (props, next) = self.read_at(r.pos, end, depth + 1)?;
            r.pos = next;
            items.push(Value::Struct(props));
        }
        Ok(Value::Array(items))
    }
}

/// `(name, value)` map helper for tests and diagnostics.
pub fn to_map(props: &Properties) -> BTreeMap<&str, &Value> {
    props.0.iter().map(|(n, v)| (n.as_str(), v)).collect()
}

//! Hand-built packages, PNGs and tarballs for the tests. Nothing here comes from
//! the CARLA content: every name and byte is synthetic.
#![allow(dead_code)]

pub mod mesh_source;

use std::collections::BTreeMap;

pub const TAG: u32 = 0x9e2a_83c1;

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xedb8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// A zlib stream made of stored (uncompressed) blocks.
pub fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut chunks: Vec<&[u8]> = data.chunks(60_000).collect();
    if chunks.is_empty() {
        chunks.push(&[]);
    }
    for (i, chunk) in chunks.iter().enumerate() {
        out.push(u8::from(i + 1 == chunks.len()));
        out.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
        out.extend_from_slice(&(!(chunk.len() as u16)).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    let mut crc_input = kind.to_vec();
    crc_input.extend_from_slice(body);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    out
}

/// A valid RGBA PNG of `width` x `height`, filled with `seed`-dependent pixels.
pub fn png(width: u32, height: u32, seed: u8) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    out.extend(chunk(b"IHDR", &header));
    let mut raw = Vec::new();
    for y in 0..height {
        raw.push(0);
        for x in 0..width {
            raw.extend_from_slice(&[seed, (x % 251) as u8, (y % 251) as u8, 255]);
        }
    }
    out.extend(chunk(b"IDAT", &zlib_stored(&raw)));
    out.extend(chunk(b"IEND", &[]));
    out
}

/// Builds an Unreal package (file version 522) with generated tables.
#[derive(Default)]
pub struct PackageBuilder {
    names: Vec<String>,
    imports: Vec<(String, String, i32, String)>,
    exports: Vec<(i32, i32, i32, String, Vec<u8>)>,
    pub tail: Vec<u8>,
    pub version: i32,
    supers: BTreeMap<i32, i32>,
}

impl PackageBuilder {
    pub fn new() -> Self {
        Self {
            version: 522,
            ..Self::default()
        }
    }

    pub fn name(&mut self, text: &str) -> i32 {
        if let Some(i) = self.names.iter().position(|n| n == text) {
            return i as i32;
        }
        self.names.push(text.to_string());
        self.names.len() as i32 - 1
    }

    pub fn fname(&mut self, text: &str) -> Vec<u8> {
        let mut out = self.name(text).to_le_bytes().to_vec();
        out.extend_from_slice(&0i32.to_le_bytes());
        out
    }

    /// Adds an import; returns its package index (negative).
    pub fn import(&mut self, class_package: &str, class: &str, outer: i32, name: &str) -> i32 {
        for text in [class_package, class, name] {
            self.name(text);
        }
        self.imports
            .push((class_package.into(), class.into(), outer, name.into()));
        -(self.imports.len() as i32)
    }

    /// An import of a package (outer 0) and the object inside it.
    pub fn import_object(&mut self, class: &str, package: &str, object: &str) -> i32 {
        let pkg = self.import("/Script/CoreUObject", "Package", 0, package);
        self.import("/Script/Engine", class, pkg, object)
    }

    pub fn export(&mut self, class_index: i32, name: &str, data: Vec<u8>) -> i32 {
        self.export_with(class_index, 0, 0, name, data)
    }

    /// An export with an owner (`outer`, a positive export index or 0) and an
    /// archetype (`template`, a package index or 0).
    pub fn export_with(
        &mut self,
        class_index: i32,
        outer: i32,
        template: i32,
        name: &str,
        data: Vec<u8>,
    ) -> i32 {
        self.name(name);
        self.exports
            .push((class_index, outer, template, name.into(), data));
        self.exports.len() as i32
    }

    /// Like `export_with` and with a super class or struct (`super_index`).
    pub fn class_export(
        &mut self,
        class_index: i32,
        super_index: i32,
        name: &str,
        data: Vec<u8>,
    ) -> i32 {
        let index = self.export_with(class_index, 0, 0, name, data);
        self.supers.insert(index, super_index);
        index
    }

    fn fstring(text: &str) -> Vec<u8> {
        if text.is_empty() {
            return 0i32.to_le_bytes().to_vec();
        }
        let mut out = (text.len() as i32 + 1).to_le_bytes().to_vec();
        out.extend_from_slice(text.as_bytes());
        out.push(0);
        out
    }

    pub fn build(&mut self) -> Vec<u8> {
        let import_size = if self.version >= 520 { 36 } else { 28 };
        let mut names = Vec::new();
        for n in self.names.clone() {
            names.extend(Self::fstring(&n));
            names.extend_from_slice(&[0, 0, 0, 0]);
        }
        let mut summary = Vec::new();
        let build_summary = |this: &Self, total: i32, name_off: i32, imp_off: i32, exp_off: i32| {
            let mut s = Vec::new();
            s.extend_from_slice(&TAG.to_le_bytes());
            s.extend_from_slice(&(-7i32).to_le_bytes());
            s.extend_from_slice(&864i32.to_le_bytes());
            s.extend_from_slice(&this.version.to_le_bytes());
            s.extend_from_slice(&0i32.to_le_bytes());
            s.extend_from_slice(&0i32.to_le_bytes());
            s.extend_from_slice(&total.to_le_bytes());
            s.extend(Self::fstring("None"));
            s.extend_from_slice(&0u32.to_le_bytes());
            s.extend_from_slice(&(this.names.len() as i32).to_le_bytes());
            s.extend_from_slice(&name_off.to_le_bytes());
            s.extend(Self::fstring(""));
            s.extend_from_slice(&0i32.to_le_bytes());
            s.extend_from_slice(&0i32.to_le_bytes());
            s.extend_from_slice(&(this.exports.len() as i32).to_le_bytes());
            s.extend_from_slice(&exp_off.to_le_bytes());
            s.extend_from_slice(&(this.imports.len() as i32).to_le_bytes());
            s.extend_from_slice(&imp_off.to_le_bytes());
            s.extend_from_slice(&[0u8; 64]);
            s
        };
        summary.extend(build_summary(self, 0, 0, 0, 0));
        let name_off = summary.len();
        let imp_off = name_off + names.len();
        let exp_off = imp_off + self.imports.len() * import_size;
        let header = exp_off + self.exports.len() * 104;
        let mut imports = Vec::new();
        for (cp, c, outer, n) in self.imports.clone() {
            imports.extend(self.fname(&cp));
            imports.extend(self.fname(&c));
            imports.extend_from_slice(&outer.to_le_bytes());
            imports.extend(self.fname(&n));
            if import_size == 36 {
                imports.extend_from_slice(&[0u8; 8]);
            }
        }
        let mut exports = Vec::new();
        let mut data = Vec::new();
        for (slot, (class, outer, template, name, bytes)) in
            self.exports.clone().into_iter().enumerate()
        {
            let super_index = self.supers.get(&(slot as i32 + 1)).copied().unwrap_or(0);
            exports.extend_from_slice(&class.to_le_bytes());
            exports.extend_from_slice(&super_index.to_le_bytes());
            exports.extend_from_slice(&template.to_le_bytes());
            exports.extend_from_slice(&outer.to_le_bytes());
            exports.extend(self.fname(&name));
            exports.extend_from_slice(&0u32.to_le_bytes());
            exports.extend_from_slice(&(bytes.len() as i64).to_le_bytes());
            exports.extend_from_slice(&((header + data.len()) as i64).to_le_bytes());
            exports.extend_from_slice(&[0u8; 12 + 16 + 4 + 4 + 4 + 20]);
            data.extend(bytes);
        }
        // Names may have grown while writing the tables.
        let mut names = Vec::new();
        for n in self.names.clone() {
            names.extend(Self::fstring(&n));
            names.extend_from_slice(&[0, 0, 0, 0]);
        }
        let imp_off = name_off + names.len();
        let exp_off = imp_off + imports.len();
        let header = exp_off + exports.len();
        let mut out = build_summary(
            self,
            header as i32,
            name_off as i32,
            imp_off as i32,
            exp_off as i32,
        );
        assert_eq!(out.len(), name_off);
        out.extend(names);
        out.extend(imports);
        out.extend(exports);
        assert_eq!(out.len(), header);
        out.extend(data);
        out.extend(&self.tail);
        out
    }
}

/// Tagged-property encoders.
pub struct Props<'a> {
    pub builder: &'a mut PackageBuilder,
    pub bytes: Vec<u8>,
}

impl<'a> Props<'a> {
    pub fn new(builder: &'a mut PackageBuilder) -> Self {
        Self {
            builder,
            bytes: Vec::new(),
        }
    }

    fn tag(&mut self, name: &str, kind: &str, size: usize, extra: &[u8]) {
        let n = self.builder.fname(name);
        let k = self.builder.fname(kind);
        self.bytes.extend(n);
        self.bytes.extend(k);
        self.bytes.extend_from_slice(&(size as i32).to_le_bytes());
        self.bytes.extend_from_slice(&0i32.to_le_bytes());
        self.bytes.extend_from_slice(extra);
        self.bytes.push(0); // no property guid
    }

    pub fn object(mut self, name: &str, index: i32) -> Self {
        self.tag(name, "ObjectProperty", 4, &[]);
        self.bytes.extend_from_slice(&index.to_le_bytes());
        self
    }

    pub fn int(mut self, name: &str, value: i32) -> Self {
        self.tag(name, "IntProperty", 4, &[]);
        self.bytes.extend_from_slice(&value.to_le_bytes());
        self
    }

    pub fn float(mut self, name: &str, value: f32) -> Self {
        self.tag(name, "FloatProperty", 4, &[]);
        self.bytes.extend_from_slice(&value.to_le_bytes());
        self
    }

    pub fn boolean(mut self, name: &str, value: bool) -> Self {
        self.tag(name, "BoolProperty", 0, &[u8::from(value)]);
        self
    }

    pub fn name_value(mut self, name: &str, value: &str) -> Self {
        let v = self.builder.fname(value);
        self.tag(name, "NameProperty", 8, &[]);
        self.bytes.extend(v);
        self
    }

    pub fn color(mut self, name: &str, rgba: [f32; 4]) -> Self {
        let mut extra = self.builder.fname("LinearColor");
        extra.extend_from_slice(&[0u8; 16]);
        self.tag(name, "StructProperty", 16, &extra);
        for c in rgba {
            self.bytes.extend_from_slice(&c.to_le_bytes());
        }
        self
    }

    pub fn structure(mut self, name: &str, struct_name: &str, inner: Vec<u8>) -> Self {
        let mut extra = self.builder.fname(struct_name);
        extra.extend_from_slice(&[0u8; 16]);
        self.tag(name, "StructProperty", inner.len(), &extra);
        self.bytes.extend(inner);
        self
    }

    /// An array of tagged structs; each element is already terminated.
    pub fn struct_array(mut self, name: &str, struct_name: &str, elements: Vec<Vec<u8>>) -> Self {
        let mut payload = (elements.len() as i32).to_le_bytes().to_vec();
        payload.extend(self.builder.fname(name));
        payload.extend(self.builder.fname("StructProperty"));
        let body: usize = elements.iter().map(Vec::len).sum();
        payload.extend_from_slice(&(body as i32).to_le_bytes());
        payload.extend_from_slice(&0i32.to_le_bytes());
        payload.extend(self.builder.fname(struct_name));
        payload.extend_from_slice(&[0u8; 16]);
        payload.push(0);
        for element in elements {
            payload.extend(element);
        }
        let extra = self.builder.fname("StructProperty");
        self.tag(name, "ArrayProperty", payload.len(), &extra);
        self.bytes.extend(payload);
        self
    }

    /// A `Vector` struct property (three `f32`).
    pub fn vector(self, name: &str, v: [f32; 3]) -> Self {
        self.native_struct(name, "Vector", &v)
    }

    /// A `Rotator` struct property: pitch, yaw, roll in degrees.
    pub fn rotator(self, name: &str, v: [f32; 3]) -> Self {
        self.native_struct(name, "Rotator", &v)
    }

    fn native_struct(mut self, name: &str, struct_name: &str, v: &[f32]) -> Self {
        let mut extra = self.builder.fname(struct_name);
        extra.extend_from_slice(&[0u8; 16]);
        self.tag(name, "StructProperty", 4 * v.len(), &extra);
        for c in v {
            self.bytes.extend_from_slice(&c.to_le_bytes());
        }
        self
    }

    /// An array of object references (package indices).
    pub fn object_array(mut self, name: &str, items: &[i32]) -> Self {
        let extra = self.builder.fname("ObjectProperty");
        self.tag(name, "ArrayProperty", 4 + 4 * items.len(), &extra);
        self.bytes
            .extend_from_slice(&(items.len() as i32).to_le_bytes());
        for i in items {
            self.bytes.extend_from_slice(&i.to_le_bytes());
        }
        self
    }

    /// A name property (an `FName`).
    pub fn name_prop(self, name: &str, value: &str) -> Self {
        self.name_value(name, value)
    }

    pub fn finish(mut self) -> Vec<u8> {
        let none = self.builder.fname("None");
        self.bytes.extend(none);
        self.bytes
    }
}

pub fn terminated(builder: &mut PackageBuilder, props: impl FnOnce(Props) -> Props) -> Vec<u8> {
    props(Props::new(builder)).finish()
}

/// A texture package whose source is `png` (raw after the exports) or its zlib
/// chunk container when `chunked`.
pub fn texture_package(
    width: i32,
    height: i32,
    png: &[u8],
    chunked: bool,
    png_flag: bool,
) -> Vec<u8> {
    let mut b = PackageBuilder::new();
    let class = b.import("/Script/CoreUObject", "Class", 0, "Texture2D");
    let source = {
        let inner = terminated(&mut b, |p| {
            p.int("SizeX", width)
                .int("SizeY", height)
                .boolean("bPNGCompressed", png_flag)
        });
        terminated(&mut b, |p| p.structure("Source", "TextureSource", inner))
    };
    b.export(class, "Texture", source);
    b.tail = if chunked {
        let compressed = zlib_stored(png);
        let mut t = TAG.to_le_bytes().to_vec();
        t.extend_from_slice(&0u32.to_le_bytes());
        t.extend_from_slice(&131_072i64.to_le_bytes());
        t.extend_from_slice(&(compressed.len() as i64).to_le_bytes());
        t.extend_from_slice(&(png.len() as i64).to_le_bytes());
        t.extend_from_slice(&(compressed.len() as i64).to_le_bytes());
        t.extend_from_slice(&(png.len() as i64).to_le_bytes());
        t.extend(compressed);
        t
    } else {
        png.to_vec()
    };
    b.build()
}

/// A static mesh package that uses the given material packages.
pub fn mesh_package(materials: &[&str]) -> Vec<u8> {
    let mut b = PackageBuilder::new();
    let class = b.import("/Script/CoreUObject", "Class", 0, "StaticMesh");
    for m in materials {
        let object = m.rsplit('/').next().unwrap();
        b.import_object("MaterialInstanceConstant", m, object);
    }
    let data = terminated(&mut b, |p| p);
    b.export(class, "Mesh", data);
    b.build()
}

/// A chunked zlib block (the container of texture sources and mesh sources).
pub fn chunked_block(raw: &[u8]) -> Vec<u8> {
    let compressed = zlib_stored(raw);
    let mut t = TAG.to_le_bytes().to_vec();
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(&131_072i64.to_le_bytes());
    t.extend_from_slice(&(compressed.len() as i64).to_le_bytes());
    t.extend_from_slice(&(raw.len() as i64).to_le_bytes());
    t.extend_from_slice(&(compressed.len() as i64).to_le_bytes());
    t.extend_from_slice(&(raw.len() as i64).to_le_bytes());
    t.extend(compressed);
    t
}

/// A static mesh package with real geometry: it imports the given material
/// packages, has one slot per `(slot name, index into materials)` entry (`None`
/// = no material) and one source block per description.
pub fn mesh_package_with_source(
    materials: &[&str],
    slots: &[(&str, Option<usize>)],
    descriptions: &[Vec<u8>],
) -> Vec<u8> {
    let mut b = PackageBuilder::new();
    let class = b.import("/Script/CoreUObject", "Class", 0, "StaticMesh");
    let imports: Vec<i32> = materials
        .iter()
        .map(|m| b.import_object("MaterialInstanceConstant", m, m.rsplit('/').next().unwrap()))
        .collect();
    let slot_structs: Vec<Vec<u8>> = slots
        .iter()
        .map(|(name, material)| {
            terminated(&mut b, |p| {
                let p = match material {
                    Some(i) => p.object("MaterialInterface", imports[*i]),
                    None => p,
                };
                p.name_value("MaterialSlotName", name)
                    .name_value("ImportedMaterialSlotName", name)
            })
        })
        .collect();
    let data = terminated(&mut b, |p| {
        p.struct_array("StaticMaterials", "StaticMaterial", slot_structs)
    });
    b.export(class, "Mesh", data);
    b.tail = descriptions.iter().flat_map(|d| chunked_block(d)).collect();
    b.build()
}

/// A level package that places the given static meshes.
pub fn level_package(meshes: &[&str]) -> Vec<u8> {
    let mut b = PackageBuilder::new();
    let class = b.import("/Script/CoreUObject", "Class", 0, "World");
    for m in meshes {
        let object = m.rsplit('/').next().unwrap();
        b.import_object("StaticMesh", m, object);
    }
    let data = terminated(&mut b, |p| p);
    b.export(class, "World", data);
    b.build()
}

/// A material instance with texture parameters `(parameter name, texture package)`,
/// scalar and colour parameters, and a parent package.
pub fn instance_package(
    parent: Option<&str>,
    textures: &[(&str, &str)],
    scalars: &[(&str, f32)],
    colours: &[(&str, [f32; 4])],
) -> Vec<u8> {
    let mut b = PackageBuilder::new();
    let class = b.import(
        "/Script/CoreUObject",
        "Class",
        0,
        "MaterialInstanceConstant",
    );
    let parent_index =
        parent.map(|p| b.import_object("Material", p, p.rsplit('/').next().unwrap()));
    let mut texture_indexes = Vec::new();
    for (_, package) in textures {
        texture_indexes.push(b.import_object(
            "Texture2D",
            package,
            package.rsplit('/').next().unwrap(),
        ));
    }
    let mut texture_elements = Vec::new();
    for ((name, _), index) in textures.iter().zip(&texture_indexes) {
        let info = terminated(&mut b, |p| p.name_value("Name", name));
        texture_elements.push(terminated(&mut b, |p| {
            p.structure("ParameterInfo", "MaterialParameterInfo", info)
                .object("ParameterValue", *index)
        }));
    }
    let mut scalar_elements = Vec::new();
    for (name, value) in scalars {
        let info = terminated(&mut b, |p| p.name_value("Name", name));
        scalar_elements.push(terminated(&mut b, |p| {
            p.structure("ParameterInfo", "MaterialParameterInfo", info)
                .float("ParameterValue", *value)
        }));
    }
    let mut colour_elements = Vec::new();
    for (name, value) in colours {
        let info = terminated(&mut b, |p| p.name_value("Name", name));
        colour_elements.push(terminated(&mut b, |p| {
            p.structure("ParameterInfo", "MaterialParameterInfo", info)
                .color("ParameterValue", *value)
        }));
    }
    let data = terminated(&mut b, |mut p| {
        if let Some(parent) = parent_index {
            p = p.object("Parent", parent);
        }
        if !scalar_elements.is_empty() {
            p = p.struct_array(
                "ScalarParameterValues",
                "ScalarParameterValue",
                scalar_elements,
            );
        }
        if !texture_elements.is_empty() {
            p = p.struct_array(
                "TextureParameterValues",
                "TextureParameterValue",
                texture_elements,
            );
        }
        if !colour_elements.is_empty() {
            p = p.struct_array(
                "VectorParameterValues",
                "VectorParameterValue",
                colour_elements,
            );
        }
        p
    });
    b.export(class, "Instance", data);
    b.build()
}

/// A master material with named texture parameters and scalar/vector defaults.
pub fn master_package(
    textures: &[(&str, &str)],
    scalars: &[(&str, f32)],
    colours: &[(&str, [f32; 4])],
) -> Vec<u8> {
    let mut b = PackageBuilder::new();
    let material = b.import("/Script/CoreUObject", "Class", 0, "Material");
    let texture_param = b.import(
        "/Script/CoreUObject",
        "Class",
        0,
        "MaterialExpressionTextureSampleParameter2D",
    );
    let scalar_param = b.import(
        "/Script/CoreUObject",
        "Class",
        0,
        "MaterialExpressionScalarParameter",
    );
    let vector_param = b.import(
        "/Script/CoreUObject",
        "Class",
        0,
        "MaterialExpressionVectorParameter",
    );
    let root = terminated(&mut b, |p| {
        p.boolean("TwoSided", true)
            .name_value("BlendMode", "BLEND_Masked")
    });
    b.export(material, "Master", root);
    for (i, (name, package)) in textures.iter().enumerate() {
        let index = b.import_object("Texture2D", package, package.rsplit('/').next().unwrap());
        let data = terminated(&mut b, |p| {
            p.name_value("ParameterName", name).object("Texture", index)
        });
        b.export(texture_param, &format!("Tex{i}"), data);
    }
    for (i, (name, value)) in scalars.iter().enumerate() {
        let data = terminated(&mut b, |p| {
            p.name_value("ParameterName", name)
                .float("DefaultValue", *value)
        });
        b.export(scalar_param, &format!("Sc{i}"), data);
    }
    for (i, (name, value)) in colours.iter().enumerate() {
        let data = terminated(&mut b, |p| {
            p.name_value("ParameterName", name)
                .color("DefaultValue", *value)
        });
        b.export(vector_param, &format!("Vec{i}"), data);
    }
    b.build()
}

/// A plain ustar archive (the `tar` crate is not allowed here).
pub fn tar(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, data) in files {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..108].copy_from_slice(b"0000644\0");
        h[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        h[156] = b'0';
        h[257..265].copy_from_slice(b"ustar\x0000");
        let sum: u64 = h
            .iter()
            .enumerate()
            .map(|(i, &b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    u64::from(b)
                }
            })
            .sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend_from_slice(&h);
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(512), 0);
    }
    out.resize(out.len() + 1024, 0);
    out
}

pub fn temp_dir(label: &str) -> std::path::PathBuf {
    let base = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("carla-art-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub type Files = BTreeMap<String, Vec<u8>>;

"""Minimal glTF 2.0 binary (.glb) reader and writer for the city-visuals tools.

Standard library plus numpy only. It reads every primitive of a glb into plain
arrays (positions, normals, uvs, colours, indices) and writes them back out
next to the untouched materials, textures, samplers and images, so a converter
can move, cull and re-encode geometry without a full glTF library.
"""

import json
import struct

import numpy as np

COMPONENT = {5120: np.int8, 5121: np.uint8, 5122: np.int16, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
TYPE_SIZE = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}


def read_glb(path):
    """Return (json, binary chunk as bytes)."""
    with open(path, "rb") as handle:
        magic, version, _length = struct.unpack("<4sII", handle.read(12))
        if magic != b"glTF" or version != 2:
            raise ValueError(f"{path}: not a glb 2.0 file")
        document, binary = None, b""
        while True:
            header = handle.read(8)
            if len(header) < 8:
                break
            size, kind = struct.unpack("<I4s", header)
            payload = handle.read(size)
            if kind == b"JSON":
                document = json.loads(payload)
            elif kind == b"BIN\x00":
                binary = payload
    if document is None:
        raise ValueError(f"{path}: no JSON chunk")
    return document, binary


def accessor_array(document, binary, index):
    """The accessor as a numpy array of shape (count,) or (count, components)."""
    accessor = document["accessors"][index]
    view = document["bufferViews"][accessor["bufferView"]]
    dtype = np.dtype(COMPONENT[accessor["componentType"]])
    width = TYPE_SIZE[accessor["type"]]
    start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
    stride = view.get("byteStride", 0) or dtype.itemsize * width
    count = accessor["count"]
    if stride == dtype.itemsize * width:
        flat = np.frombuffer(binary, dtype=dtype, count=count * width, offset=start)
    else:
        rows = np.frombuffer(binary, dtype=np.uint8, count=(count - 1) * stride + dtype.itemsize * width, offset=start)
        flat = np.lib.stride_tricks.as_strided(rows, shape=(count, dtype.itemsize * width), strides=(stride, 1))
        flat = np.ascontiguousarray(flat).view(dtype).reshape(count * width)
    return flat.reshape(count, width) if width > 1 else flat.copy()


def image_bytes(document, binary, index):
    view = document["bufferViews"][document["images"][index]["bufferView"]]
    start = view.get("byteOffset", 0)
    return binary[start:start + view["byteLength"]]


def write_glb(path, document, binary):
    """Write document + binary chunk, padding as the spec requires."""
    text = json.dumps(document, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    binary = bytes(binary) + b"\x00" * (-len(binary) % 4)
    total = 12 + 8 + len(text) + 8 + len(binary)
    with open(path, "wb") as handle:
        handle.write(struct.pack("<4sII", b"glTF", 2, total))
        handle.write(struct.pack("<I4s", len(text), b"JSON") + text)
        handle.write(struct.pack("<I4s", len(binary), b"BIN\x00") + binary)


class BufferBuilder:
    """Appends aligned arrays and images to one binary chunk, creating views and accessors."""

    def __init__(self, document):
        self.document = document
        self.chunks = []
        self.size = 0
        document["bufferViews"] = []
        document["accessors"] = []

    def _view(self, data, target=None):
        pad = -self.size % 4
        if pad:
            self.chunks.append(b"\x00" * pad)
            self.size += pad
        view = {"buffer": 0, "byteOffset": self.size, "byteLength": len(data)}
        if target:
            view["target"] = target
        self.chunks.append(data)
        self.size += len(data)
        self.document["bufferViews"].append(view)
        return len(self.document["bufferViews"]) - 1

    def image(self, data):
        return self._view(data)

    def accessor(self, array, kind, target, with_bounds=False):
        array = np.ascontiguousarray(array)
        component = {np.dtype(np.float32): 5126, np.dtype(np.uint32): 5125, np.dtype(np.uint16): 5123,
                     np.dtype(np.uint8): 5121}[array.dtype]
        entry = {"bufferView": self._view(array.tobytes(), target), "componentType": component,
                 "count": int(array.shape[0]), "type": kind}
        if with_bounds and array.size:
            entry["min"] = [float(v) for v in array.min(axis=0)]
            entry["max"] = [float(v) for v in array.max(axis=0)]
        self.document["accessors"].append(entry)
        return len(self.document["accessors"]) - 1

    def binary(self):
        self.document["buffers"] = [{"byteLength": self.size}]
        return b"".join(self.chunks)

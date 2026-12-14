"""Coordinate frames of the city-visuals pipeline.

* OSM2World writes a glTF whose X is east, Y is up and Z is SOUTH (north is -Z),
  in a WGS84 tangent plane (ENU) at `scenes[0].extras.origin` (a `TangentPlaneMapProjection`).
* The project frame is the one of `apps/osm2xodr/src/project.rs`: metres east (+X) and
  north (+Y) of a local origin, Z up, right-handed, with the first-order scales of
  the WGS84 radii of curvature at that origin.

`o2w_to_project` goes between them through geodetic latitude and longitude, so
the two different planes (and origins) cannot introduce an offset.
"""

import math

import numpy as np

A = 6_378_137.0
E2 = 0.006_694_379_990_14
B = A * math.sqrt(1.0 - E2)


class Project:
    """Python twin of `Projection` in apps/osm2xodr/src/project.rs."""

    def __init__(self, lat0, lon0):
        self.lat0, self.lon0 = lat0, lon0
        s = math.sin(math.radians(lat0))
        w = 1.0 - E2 * s * s
        meridional = A * (1.0 - E2) / (w * math.sqrt(w))
        prime_vertical = A / math.sqrt(w)
        self.m_lat = math.radians(meridional)
        self.m_lon = math.radians(prime_vertical * math.cos(math.radians(lat0)))

    def forward(self, lat, lon):
        return (np.asarray(lon) - self.lon0) * self.m_lon, (np.asarray(lat) - self.lat0) * self.m_lat


def ecef(lat, lon, h=0.0):
    lat, lon = np.radians(lat), np.radians(lon)
    n = A / np.sqrt(1.0 - E2 * np.sin(lat) ** 2)
    return np.stack([(n + h) * np.cos(lat) * np.cos(lon), (n + h) * np.cos(lat) * np.sin(lon),
                     (n * (1.0 - E2) + h) * np.sin(lat)], axis=-1)


def lat_lon_from_ecef(p):
    x, y, z = p[..., 0], p[..., 1], p[..., 2]
    lon = np.arctan2(y, x)
    r = np.hypot(x, y)
    lat = np.arctan2(z, r * (1.0 - E2))
    for _ in range(6):
        n = A / np.sqrt(1.0 - E2 * np.sin(lat) ** 2)
        lat = np.arctan2(z + E2 * n * np.sin(lat), r)
    return np.degrees(lat), np.degrees(lon)


class TangentPlane:
    """Inverse of OSM2World's `TangentPlaneMapProjection` (east, north metres to lat, lon)."""

    def __init__(self, lat0, lon0):
        self.origin = ecef(lat0, lon0)
        la, lo = math.radians(lat0), math.radians(lon0)
        self.east = np.array([-math.sin(lo), math.cos(lo), 0.0])
        self.north = np.array([-math.sin(la) * math.cos(lo), -math.sin(la) * math.sin(lo), math.cos(la)])
        self.down = np.array([-math.cos(la) * math.cos(lo), -math.cos(la) * math.sin(lo), -math.sin(la)])

    def to_lat_lon(self, east, north):
        p = self.origin + np.outer(east, self.east) + np.outer(north, self.north)
        # intersect the line p + t * down with the ellipsoid x^2/A^2 + y^2/A^2 + z^2/B^2 = 1
        d = self.down
        qa = (d[0] ** 2 + d[1] ** 2) / A**2 + d[2] ** 2 / B**2
        qb = 2.0 * ((p[:, 0] * d[0] + p[:, 1] * d[1]) / A**2 + p[:, 2] * d[2] / B**2)
        qc = (p[:, 0] ** 2 + p[:, 1] ** 2) / A**2 + p[:, 2] ** 2 / B**2 - 1.0
        t = (-qb - np.sqrt(qb * qb - 4.0 * qa * qc)) / (2.0 * qa)
        t = np.where(np.abs(t) > 1e5, (-qb + np.sqrt(qb * qb - 4.0 * qa * qc)) / (2.0 * qa), t)
        return lat_lon_from_ecef(p + t[:, None] * d)

    def forward(self, lat, lon):
        """OSM2World's own forward projection (used by the self-test only)."""
        delta = ecef(lat, lon) - self.origin
        return float(delta @ self.east), float(delta @ self.north)


class Frame:
    """Maps OSM2World glTF positions to the project frame (X east, Y north, Z up)."""

    def __init__(self, o2w_origin, project_origin):
        self.plane = TangentPlane(*o2w_origin)
        self.project = Project(*project_origin)

    def positions(self, xyz):
        xyz = np.asarray(xyz, dtype=np.float64)
        lat, lon = self.plane.to_lat_lon(xyz[:, 0], -xyz[:, 2])
        east, north = self.project.forward(lat, lon)
        return np.stack([east, north, xyz[:, 1]], axis=1)

    @staticmethod
    def directions(vectors):
        v = np.asarray(vectors, dtype=np.float64)
        return np.stack([v[:, 0], -v[:, 2], v[:, 1]], axis=1)

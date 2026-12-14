#!/usr/bin/env python3
"""Negative and positive tests of ci/check-assets-manifest.py.

Each test builds a throwaway repository under $TMPDIR (never assets/), breaks one
property and expects the check to name it. Run through
`ci/check-assets-manifest.sh --self-test`. ASSETS_CHECKER points the tests at a
mutated copy of the checker (the mutation checks of docs/TEST_REPORT.md).
"""

import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
CHECKER = Path(os.environ.get("ASSETS_CHECKER") or HERE.parent.parent / "ci" / "check-assets-manifest.py")
sys.dont_write_bytecode = True
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("checker", CHECKER)
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)

PACKAGE_SCRIPT = '''#!/usr/bin/env bash
"$out/simctl" map pack assets/maps/demo "$out/maps/demo.carsymmap" >/dev/null
forbidden=$(cd "$out" && fd --hidden --no-ignore -i '(^\\.env|\\.pem$|carla|town[0-9])' .)
'''
PRESETS = 'exclude_filter="tests/*, *.carsymart, *.carsymcity, city-*.glb"\n'

BRANDS = 'const BRANDS: &[&str] = &[\n    "acme",\n    "roadster9",\n];\n'


def record(asset_id, file, **changes):
    base = {
        "asset_id": asset_id, "kind": "road_network", "source": "own work", "source_sha256": None,
        "derived_file": file, "derived_sha256": "0" * 64, "licence": "MIT", "attribution": "Test project",
        "third_party_content": "none_in_package", "redistribution": "cleared",
        "evidence": "own work", "status": "documented", "ships_in_distribution": False,
    }
    base.update(changes)
    return base


class Fixture:
    """A small repository: one packed map (ships), one embedded file (ships), one local file (does not)."""

    def __init__(self):
        self.dir = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR"))
        self.root = Path(self.dir.name)
        self.write("assets/maps/demo/map.xodr", "<OpenDRIVE/>\n")
        self.write("assets/vehicles/v.json", '{"rows": []}\n')
        self.write("assets/other/notes.txt", "not shipped\n")
        self.write("crates/c/src/lib.rs", 'const V: &str = include_str!("../../../assets/vehicles/v.json");\n')
        self.write("ci/package-linux.sh", PACKAGE_SCRIPT)
        self.write(".gitignore", "/target/\n/data/raw/\n")
        self.write("apps/godot-project/export_presets.cfg", PRESETS)
        self.write("apps/godot-project/main.gd", "extends Node\n")
        self.write("crates/sim-assets/tests/catalogue.rs", BRANDS)
        self.manifest = {
            "schema_version": 1,
            "assets": [
                record("demo-map", "assets/maps/demo/map.xodr", ships_in_distribution=True),
                record("notes", "assets/other/notes.txt", kind="licence_text"),
                record("vehicles", "assets/vehicles/v.json", kind="vehicle_data", ships_in_distribution=True),
            ],
            "excluded": [],
        }
        self.save()

    def write(self, relative, text):
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def save(self, rehash=True):
        (self.root / checker.MANIFEST).write_text(checker.canonical(self.manifest))
        if rehash:
            checker.update_hashes(self.root)
            self.manifest = json.loads((self.root / checker.MANIFEST).read_text())

    def record(self, asset_id):
        return next(r for r in self.manifest["assets"] if r["asset_id"] == asset_id)

    def problems(self):
        return checker.check(self.root)

    def close(self):
        self.dir.cleanup()


class ManifestCheck(unittest.TestCase):
    def setUp(self):
        self.fx = Fixture()
        self.addCleanup(self.fx.close)

    def fails(self, *fragments):
        problems = self.fx.problems()
        self.assertTrue(problems, "the check passed but must fail")
        text = "\n".join(problems)
        for fragment in fragments:
            self.assertIn(fragment, text)

    def test_a_clean_fixture_passes(self):
        self.assertEqual(self.fx.problems(), [])

    def test_a_file_without_a_record_fails(self):
        self.fx.write("assets/other/extra.bin", "new asset\n")
        self.fails("assets/other/extra.bin", "no record")

    def test_an_excluded_file_needs_a_reason_and_is_accepted(self):
        self.fx.write("assets/other/extra.md", "doc\n")
        self.fx.manifest["excluded"] = [{"path": "assets/other/extra.md", "reason": "documentation"}]
        self.fx.save()
        self.assertEqual(self.fx.problems(), [])
        self.fx.manifest["excluded"][0]["reason"] = " "
        self.fx.save(rehash=False)
        self.fails("excluded[0]")

    def test_a_shipped_file_without_a_record_fails(self):
        self.fx.write("assets/maps/demo/extra.json", "{}\n")
        self.fx.manifest["excluded"] = [{"path": "assets/maps/demo/extra.json", "reason": "x"}]
        self.fx.save()
        self.fails("assets/maps/demo/extra.json", "shipped", "excluded")

    def test_a_shipped_file_outside_assets_without_a_record_fails(self):
        self.fx.write("fixtures/hill/map.xodr", "<OpenDRIVE/>\n")
        self.fx.write("ci/package-linux.sh", PACKAGE_SCRIPT + '"$out/simctl" map pack fixtures/hill "$out/e.carsymmap"\n')
        self.fails("fixtures/hill/map.xodr", "has no record")

    def test_a_wrong_hash_fails(self):
        self.fx.record("notes")["derived_sha256"] = "1" * 64
        self.fx.save(rehash=False)
        self.fails("SHA-256 of assets/other/notes.txt")

    def test_a_changed_file_fails(self):
        self.fx.write("assets/other/notes.txt", "changed after the record\n")
        self.fails("SHA-256 of assets/other/notes.txt")

    def test_restricted_but_shipping_fails(self):
        self.fx.record("demo-map")["redistribution"] = "restricted"
        self.fx.save()
        self.fails("ships in the distribution but redistribution is restricted")

    def test_pending_verification_but_shipping_fails(self):
        record = self.fx.record("vehicles")
        record.update(redistribution="pending_verification", status="open")
        self.fx.save()
        self.fails("pending_verification")

    def test_unknown_third_party_content_but_shipping_fails(self):
        self.fx.record("vehicles")["third_party_content"] = "unknown"
        self.fx.save()
        self.fails("third-party content is unknown")

    def test_restricted_not_shipping_passes(self):
        self.fx.record("notes")["redistribution"] = "restricted"
        self.fx.save()
        self.assertEqual(self.fx.problems(), [])

    def test_shipping_flag_must_match_the_package(self):
        self.fx.record("demo-map")["ships_in_distribution"] = False
        self.fx.save()
        self.fails("shipped (packed from assets/maps/demo) but its record says ships_in_distribution=false")
        self.fx.record("demo-map")["ships_in_distribution"] = True
        self.fx.record("notes")["ships_in_distribution"] = True
        self.fx.save()
        self.fails("the record says it ships but the distribution does not ship it")

    def test_an_embedded_file_must_be_declared_shipping(self):
        self.fx.record("vehicles")["ships_in_distribution"] = False
        self.fx.save()
        self.fails("embedded by crates/c/src/lib.rs")

    def test_a_quoted_letter_fails_in_any_text(self):
        for text in ("Dear " + "David, thank you", "the CARLA Project" + " Team says", "Kind " + "regards,"):
            with self.subTest(text=text):
                fx = Fixture()
                self.addCleanup(fx.close)
                fx.record("notes")["evidence"] = text
                fx.save()
                self.assertIn("quoted letter", "\n".join(fx.problems()))
        self.fx.manifest["excluded"] = [{"path": "assets/other/notes.txt", "reason": "Dear " + "David"}]
        self.fx.manifest["assets"].pop(1)
        self.fx.save()
        self.fails("quoted letter")

    def test_a_brand_name_in_a_user_facing_field_fails(self):
        self.fx.record("notes")["attribution"] = "Roadster9 drawings by Acme"
        self.fx.save()
        self.fails("`attribution` names a maker or model ('roadster9')", "'acme'")

    def test_a_brand_name_in_source_is_not_user_facing(self):
        self.fx.record("notes")["source"] = "vehicle.acme.roadster9 blueprint id"
        self.fx.save()
        self.assertEqual(self.fx.problems(), [])

    def test_unknown_missing_and_mistyped_fields_fail(self):
        self.fx.manifest["assets"][1].pop("evidence")
        (self.fx.root / checker.MANIFEST).write_text(json.dumps(self.fx.manifest, indent=2))
        self.fails("missing field(s) ['evidence']")
        self.fx.manifest["assets"][1]["evidence"] = "x"
        self.fx.manifest["assets"][1]["unexpected"] = 1
        (self.fx.root / checker.MANIFEST).write_text(json.dumps(self.fx.manifest, indent=2))
        self.fails("unknown field(s) ['unexpected']")

    def test_bad_values_fail(self):
        for field, value, fragment in (
            ("redistribution", "yes", "`redistribution`"),
            ("kind", "texture", "`kind`"),
            ("licence", "do whatever", "SPDX"),
            ("source_sha256", "abc", "`source_sha256`"),
            ("derived_file", "../outside.txt", "`derived_file`"),
            ("derived_file", "assets/nope.txt", "`derived_file`"),
            ("ships_in_distribution", "false", "true or false"),
            ("evidence", "", "`evidence`"),
        ):
            with self.subTest(field=field, value=value):
                fx = Fixture()
                self.addCleanup(fx.close)
                fx.record("notes")[field] = value
                (fx.root / checker.MANIFEST).write_text(json.dumps(fx.manifest, indent=2))
                self.assertIn(fragment, "\n".join(fx.problems()))

    def test_duplicates_order_and_layout_fail(self):
        self.fx.manifest["assets"].reverse()
        (self.fx.root / checker.MANIFEST).write_text(checker.canonical(self.fx.manifest))
        self.fails("sorted by asset_id")
        self.fx.manifest["assets"].sort(key=lambda r: r["asset_id"])
        self.fx.manifest["assets"].append(dict(self.fx.record("notes")))
        self.fx.save(rehash=False)
        self.fails("duplicate asset_id 'notes'", "duplicate derived_file")
        (self.fx.root / checker.MANIFEST).write_text('{"schema_version": 1, "schema_version": 1}')
        self.fails("duplicate key")

    def test_non_canonical_layout_fails(self):
        self.fx.save()
        path = self.fx.root / checker.MANIFEST
        path.write_text(json.dumps(json.loads(path.read_text())))
        self.fails("canonical form")

    def test_cleared_needs_documented_status(self):
        self.fx.record("notes")["status"] = "open"
        self.fx.save()
        self.fails("`cleared` needs status `documented`")

    def test_local_art_cannot_get_into_the_export(self):
        # data/raw must stay git-ignored.
        self.fx.write(".gitignore", "/target/\n")
        self.fails("`/data/raw/` is not ignored")
        self.fx.write(".gitignore", "/data/raw/\n")
        self.assertEqual(self.fx.problems(), [])
        # The export preset must keep excluding art packages.
        self.fx.write("apps/godot-project/export_presets.cfg", 'exclude_filter="tests/*"\n')
        self.fails("must exclude *.carsymart")
        self.fx.write("apps/godot-project/export_presets.cfg", PRESETS)
        # A link, or a copy of the package, inside the exported project.
        (self.fx.root / "data" / "raw").mkdir(parents=True)
        (self.fx.root / "data" / "raw" / "town.carsymart").write_text("x")
        link = self.fx.root / "apps" / "godot-project" / "art"
        link.symlink_to(self.fx.root / "data" / "raw")
        self.fails("apps/godot-project/art", "a link")
        link.unlink()
        self.fx.write("apps/godot-project/town.carsymart", "x")
        self.fails("an art package inside")
        (self.fx.root / "apps/godot-project/town.carsymart").unlink()
        self.assertEqual(self.fx.problems(), [])
        # The packaging script must not name raw data or lose its file-name filter.
        self.fx.write("ci/package-linux.sh", PACKAGE_SCRIPT + 'cp -r data/raw "$out/"\n')
        self.fails("names local art or raw data")
        self.fx.write("ci/package-linux.sh", PACKAGE_SCRIPT.replace("carla|", ""))
        self.fails("keep `carla` and `town`")

    def test_vehicle_art_can_only_live_below_data_raw(self):
        # Complete vehicle art is local-only (vehicles*.carsymart, yes_trademarks): below data/raw it
        # is fine, anywhere else it fails.
        (self.fx.root / "data" / "raw" / "art").mkdir(parents=True)
        (self.fx.root / "data" / "raw" / "art" / "vehicles.carsymart").write_text("x")
        self.assertEqual(self.fx.problems(), [])
        # In the exported project, in an export directory, or anywhere else in the tree.
        for where in ("apps/godot-project/vehicles.carsymart", "apps/godot-project/art/vehicles-all.carsymart",
                      "dist/carsym/vehicles.carsymart", "docs/vehicles.carsymart", "vehicles.carsymart"):
            self.fx.write(where, "x")
            self.fails("restricted local-only vehicle art", where)
            (self.fx.root / where).unlink()
        self.assertEqual(self.fx.problems(), [])
        # Another package of the same family is not caught by the vehicle rule.
        self.fx.write("docs/town.carsymart", "x")
        self.assertEqual(self.fx.problems(), [])
        (self.fx.root / "docs/town.carsymart").unlink()
        # A preset that includes it, or a packaging script that names it.
        self.fx.write("apps/godot-project/export_presets.cfg",
                      PRESETS + 'include_filter="data/raw/art/vehicles.carsymart"\n')
        self.fails("includes the local-only vehicle package")
        self.fx.write("apps/godot-project/export_presets.cfg", PRESETS)
        self.fx.write("ci/package-linux.sh", PACKAGE_SCRIPT + 'cp art/vehicles.carsymart "$out/"\n')
        self.fails("names the local-only vehicle package")
        self.fx.write("ci/package-linux.sh", PACKAGE_SCRIPT)
        self.assertEqual(self.fx.problems(), [])

    def test_local_carla_city_visuals_can_only_live_below_data_raw(self):
        # The `local-carla` city preset (CARLA textures, personal local use): fine below data/raw,
        # a failure anywhere else, in a packaging line, or as a shipped record.
        (self.fx.root / "data" / "raw" / "city" / "out" / "local-carla").mkdir(parents=True)
        (self.fx.root / "data" / "raw" / "city" / "out" / "local-carla" / "city-local-carla.glb").write_text("x")
        self.assertEqual(self.fx.problems(), [])
        for where in ("apps/godot-project/city-local-carla.glb", "dist/carsym/city-local-carla.glb",
                      "docs/local-carla/notes.txt", "city-local-carla.glb"):
            self.fx.write(where, "x")
            # A file inside a `local-carla` directory is reported as the directory.
            self.fails("local-only city art", where.split("/notes.txt")[0])
            (self.fx.root / where).unlink()
            parent = (self.fx.root / where).parent
            if parent.name == "local-carla":
                parent.rmdir()
        self.assertEqual(self.fx.problems(), [])
        # The public preset is not caught, and neither is a plain city glb.
        self.fx.write("docs/city-cc0.glb", "x")
        self.assertEqual(self.fx.problems(), [])
        (self.fx.root / "docs/city-cc0.glb").unlink()
        self.fx.write("ci/package-linux.sh", PACKAGE_SCRIPT + 'cp data/x/city-local-carla.glb "$out/"\n')
        self.fails("names the local-only city visuals")
        self.fx.write("ci/package-linux.sh", PACKAGE_SCRIPT)
        # A texture-set record of unreviewed CARLA textures must be restricted and must not ship.
        self.fx.write("assets/other/ids.txt", "ids only\n")
        self.fx.manifest["assets"].append(
            record("city-carla", "assets/other/ids.txt", kind="texture_set", third_party_content="unknown",
                   redistribution="restricted", ships_in_distribution=True))
        self.fx.manifest["assets"].sort(key=lambda r: r["asset_id"])
        self.fx.save()
        self.fails("ships in the distribution but redistribution is restricted")

    def test_a_built_osm_city_can_never_be_exported_or_packaged(self):
        # H3-15: the Godot node loads a city glb (or `.carsymcity`) from the player's machine; the file
        # is generated local data of either style and never part of the project, a preset or the package.
        (self.fx.root / "data" / "raw" / "city" / "out" / "cc0").mkdir(parents=True)
        (self.fx.root / "data" / "raw" / "city" / "out" / "cc0" / "city-cc0.game.glb").write_text("x")
        (self.fx.root / "data" / "raw" / "city" / "eixample.carsymcity").write_text("x")
        self.assertEqual(self.fx.problems(), [])
        # In the exported project, either style, either container.
        for where in ("apps/godot-project/city-cc0.glb", "apps/godot-project/city-cc0.game.glb",
                      "apps/godot-project/city/eixample.carsymcity"):
            self.fx.write(where, "x")
            self.fails("a built city inside", where) if where.endswith(".glb") else self.fails("built city", where)
            (self.fx.root / where).unlink()
        (self.fx.root / "apps/godot-project/city").rmdir()
        # Anywhere else in the tree a `.carsymcity` is a defect too (a plain glb of the tests is not).
        for where in ("docs/eixample.carsymcity", "dist/carsym/eixample.carsymcity", "eixample.carsymcity"):
            self.fx.write(where, "x")
            self.fails("outside data/raw/", where)
            (self.fx.root / where).unlink()
        self.assertEqual(self.fx.problems(), [])
        # The export preset must keep excluding them.
        self.fx.write("apps/godot-project/export_presets.cfg", 'exclude_filter="tests/*, *.carsymart"\n')
        self.fails("must exclude *.carsymcity and city-*.glb")
        self.fx.write("apps/godot-project/export_presets.cfg", PRESETS + 'include_filter="city-cc0.glb"\n')
        self.fails("includes a built city")
        self.fx.write("apps/godot-project/export_presets.cfg", PRESETS + 'export_files=PackedStringArray("res://eixample.carsymcity")\n')
        self.fails("includes a built city")
        self.fx.write("apps/godot-project/export_presets.cfg", PRESETS)
        # The packaging script must not name a built city.
        for line in ('cp data/raw/city/out/cc0/city-cc0.glb "$out/"\n', 'cp x/eixample.carsymcity "$out/"\n', 'cp assets/city-cc0.glb "$out/"\n'):
            self.fx.write("ci/package-linux.sh", PACKAGE_SCRIPT + line)
            self.fails("names a built city")
        self.fx.write("ci/package-linux.sh", PACKAGE_SCRIPT)
        self.assertEqual(self.fx.problems(), [])

    def test_a_record_with_trademarks_must_be_restricted_and_not_ship(self):
        self.fx.manifest["assets"].append(
            record("vehicle-art-local", "assets/other/vehicle-note.txt", kind="art_extract",
                   third_party_content="yes_trademarks", redistribution="restricted"))
        self.fx.write("assets/other/vehicle-note.txt", "local only\n")
        self.fx.manifest["assets"].sort(key=lambda r: r["asset_id"])
        self.fx.save()
        self.assertEqual(self.fx.problems(), [])
        self.fx.record("vehicle-art-local")["redistribution"] = "attribution_required"
        self.fx.save()
        self.fails("`yes_trademarks` content must be `restricted` and not shipped")
        self.fx.record("vehicle-art-local")["redistribution"] = "restricted"
        self.fx.record("vehicle-art-local")["ships_in_distribution"] = True
        self.fx.save()
        self.fails("`yes_trademarks` content must be `restricted` and not shipped", "ships in the distribution")

    def test_the_command_line_exits_non_zero_on_a_failure(self):
        command = [sys.executable, "-I", str(CHECKER), "--root", str(self.fx.root)]
        self.assertEqual(subprocess.run(command, capture_output=True).returncode, 0)
        self.fx.write("assets/other/extra.bin", "x\n")
        run = subprocess.run(command, capture_output=True, text=True)
        self.assertEqual(run.returncode, 1)
        self.assertIn("extra.bin", run.stderr)

    def test_the_real_tree_passes(self):
        self.assertEqual(checker.check(HERE.parent.parent), [])


if __name__ == "__main__":
    unittest.main()

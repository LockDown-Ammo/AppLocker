import os
import tempfile
import unittest

from applocker_gui import elevator_client, locations, rules_file


class RulesFileTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self._old = os.environ.get("APPLOCKER_DIR")
        os.environ["APPLOCKER_DIR"] = self._tmp.name

    def tearDown(self):
        if self._old is None:
            os.environ.pop("APPLOCKER_DIR", None)
        else:
            os.environ["APPLOCKER_DIR"] = self._old
        self._tmp.cleanup()

    def _write(self, text):
        with open(os.path.join(self._tmp.name, "applocker.conf"), "w", encoding="utf-8", newline="") as f:
            f.write(text)

    def test_missing_file_gives_no_rules(self):
        self.assertEqual(rules_file.load(), [])

    def test_parses_names_wait_and_prompt_if(self):
        self._write(
            "# comment\r\n"
            "app=chrome.exe;wait;prompt_if=--profile-directory=Profile 2\r\n"
            "app=Foo.EXE\r\n"
            "not a rule\r\n"
            "app=\r\n"
        )
        self.assertEqual(
            rules_file.load(),
            [
                {"name": "chrome.exe", "wait": True, "prompt_if": "--profile-directory=Profile 2"},
                {"name": "foo.exe", "wait": False, "prompt_if": None},
            ],
        )

    def test_locations_follow_the_override(self):
        self.assertEqual(locations.install_dir(), self._tmp.name)
        self.assertTrue(locations.rules_path().endswith("applocker.conf"))
        self.assertTrue(locations.elevator_path().endswith("AppLockerElevator.exe"))


class ElevatorClientTests(unittest.TestCase):
    def test_known_and_unknown_exit_codes_have_messages(self):
        self.assertTrue(elevator_client.describe(0))
        self.assertIn("password", elevator_client.describe(1).lower())
        self.assertIn("99", elevator_client.describe(99))

    def test_missing_elevator_reports_code_21(self):
        with tempfile.TemporaryDirectory() as empty:
            old = os.environ.get("APPLOCKER_DIR")
            os.environ["APPLOCKER_DIR"] = empty
            try:
                self.assertEqual(elevator_client.apply([]), 21)
            finally:
                if old is None:
                    os.environ.pop("APPLOCKER_DIR", None)
                else:
                    os.environ["APPLOCKER_DIR"] = old


if __name__ == "__main__":
    unittest.main()

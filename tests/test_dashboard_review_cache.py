import json
import tempfile
import unittest
from pathlib import Path

from pipeline.dashboard_server import _ReviewCache
from pipeline.review import ReviewSession


class TestDashboardReviewCache(unittest.TestCase):
    def test_external_decision_and_changed_dataset(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "records.jsonl"
            path.write_text('{"id":"a"}\n', encoding="utf-8")
            cache = _ReviewCache()
            first = cache.open(path)
            external = ReviewSession(path)
            external.decide(external.pending()[0], "approved")
            reopened = cache.open(path)
            self.assertIs(reopened, first)
            self.assertEqual(reopened.pending(), [])
            with path.open("a", encoding="utf-8") as output:
                output.write(json.dumps({"id": "b"}) + "\n")
            self.assertEqual(cache.open(path).pending(), [{"id": "b"}])

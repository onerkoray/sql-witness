import unittest
from collections import Counter

from katkilar import compare, hours


class ContributionTests(unittest.TestCase):
    def test_order_is_irrelevant(self):
        rows = [(1, 7), (2, 3)]
        self.assertEqual(compare(rows, rows[::-1])[0], "AYNI")

    def test_duplicate_count_even_when_distinct_keys_are_equal(self):
        a, b = (1, 7), (2, 7)
        self.assertEqual(compare([a, a, b], [a, b, b]),
                         ("KATKI DEĞİŞTİ", Counter([a]), Counter([b])))

    def test_equal_totals_swapped_amounts(self):
        self.assertEqual(compare([(1, 7), (2, 8)], [(1, 8), (2, 7)])[0], "KATKI DEĞİŞTİ")

    def test_changed_total(self):
        self.assertEqual(compare([(1, 7)], [(1, 8)])[0], "ÖZET DEĞİŞTİ")

    def test_empty(self):
        self.assertEqual(compare([], [])[0], "AYNI")
        self.assertEqual(compare([], [(1, 0)])[0], "ÖZET DEĞİŞTİ")

    def test_half_open_hours(self):
        self.assertEqual(list(hours(10, "-5400:5400")), [9, 10, 11])
        self.assertEqual(list(hours(10, "-3600:3600")), [9, 10])


if __name__ == "__main__":
    unittest.main()

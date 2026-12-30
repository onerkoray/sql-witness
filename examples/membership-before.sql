SELECT id, amount FROM entries
INTERSECT
SELECT entry_id, amount FROM holds;

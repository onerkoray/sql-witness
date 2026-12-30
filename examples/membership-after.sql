SELECT id, amount FROM entries
EXCEPT
SELECT entry_id, amount FROM holds;

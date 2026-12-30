SELECT 1 AS id, COUNT(*) + CASE WHEN MAX(marked)=1 THEN 30 ELSE 0 END AS total FROM ledger;

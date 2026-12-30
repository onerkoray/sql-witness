-- Extra rows in a separate partition for the window.sql example.
WITH RECURSIVE series(n) AS (
    SELECT 1 UNION ALL SELECT n + 1 FROM series WHERE n < 10000
)
INSERT INTO orders SELECT -n, 'GB', n FROM series;

CREATE TABLE payments (
    id INTEGER NOT NULL, region TEXT NOT NULL, account INTEGER NOT NULL,
    amount INTEGER NOT NULL, channel TEXT NOT NULL, PRIMARY KEY (id, region)
);
WITH RECURSIVE series(n) AS (
    SELECT 1 UNION ALL SELECT n + 1 FROM series WHERE n < 100000
)
INSERT INTO payments SELECT n, 'DE', 7, 1, 'shared' FROM series;
INSERT INTO payments VALUES
    (100001, 'TR', 7, 400, 'old'),
    (100002, 'TR', 7, 600, 'shared'),
    (100003, 'TR', 7, 400, 'new');
CREATE INDEX payments_focus ON payments(region, account, id);

WITH events(region, seq, amount) AS (
    SELECT region, id, amount FROM orders
    UNION ALL
    SELECT region, id, -amount FROM refunds
)
SELECT seq, balance
FROM (
    SELECT seq, SUM(amount) OVER (
        PARTITION BY region ORDER BY seq DESC
        ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW
    ) AS balance
    FROM events
) AS running;

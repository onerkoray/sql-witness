SELECT id, amount,
       CAST(SUM(amount) OVER (
           PARTITION BY team ORDER BY id
           ROWS BETWEEN 1 PRECEDING AND CURRENT ROW
       ) AS BIGINT) AS balance
FROM entries;

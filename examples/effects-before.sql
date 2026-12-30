SELECT e.id, e.amount,
       (SELECT CAST(SUM(x.amount) AS BIGINT)
        FROM entries AS x
        WHERE x.team = e.team AND x.id <= e.id) AS balance
FROM entries AS e;

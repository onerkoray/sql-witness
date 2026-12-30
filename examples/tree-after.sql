WITH RECURSIVE tree(node_id, level_no, amount) AS (
    SELECT id, 0, amount FROM units WHERE id = 10
    UNION ALL
    SELECT u.id, t.level_no + 1, u.amount
    FROM tree AS t JOIN units AS u ON u.parent_id = t.node_id
)
SELECT level_no,
       CAST(SUM(SUM(amount)) OVER (
           ORDER BY level_no DESC ROWS BETWEEN 1 PRECEDING AND CURRENT ROW
       ) AS BIGINT) AS total
FROM tree
GROUP BY level_no
HAVING SUM(amount) > 0;

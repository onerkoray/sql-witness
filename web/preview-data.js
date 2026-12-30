const previewData = {
  "fixture": "CREATE TABLE ledger(seq INTEGER PRIMARY KEY, marked INTEGER NOT NULL);\nWITH RECURSIVE numbers(n) AS (\n  SELECT 1 UNION ALL SELECT n + 1 FROM numbers WHERE n < 8192\n)\nINSERT INTO ledger SELECT n, CASE WHEN n IN (1777, 5321, 8189) THEN 1 ELSE 0 END FROM numbers;\n",
  "runs": [
    {
      "pool": 8192,
      "retained": 10,
      "group_probes": 95,
      "minimum": 3,
      "ordered_masks": 175,
      "space": 1023,
      "estimates": {
        "1777": {
          "interval": [
            7.274031343518761,
            12.706437406481239
          ],
          "mean": 9.990234375,
          "standard_error": 0.4420496210061043
        },
        "5321": {
          "interval": [
            7.244734468518761,
            12.677140531481239
          ],
          "mean": 9.9609375,
          "standard_error": 0.44172399427401926
        },
        "8189": {
          "interval": [
            7.332625093518761,
            12.765031156481239
          ],
          "mean": 10.048828125,
          "standard_error": 0.44269447026381453
        }
      },
      "sampling": {
        "absolute_bound": 32,
        "additional_masks": 839,
        "confidence": 0.95,
        "interval_method": "hoeffding",
        "permutations": 1024,
        "seed": 2026
      },
      "elapsed_ms": 1679.03,
      "source_unchanged": true,
      "database": "SQLite",
      "engine": "sql-witness 0.14.0-dev.1"
    },
    {
      "pool": 8192,
      "retained": 16,
      "group_probes": 95,
      "minimum": 3,
      "ordered_masks": 696,
      "space": 65535,
      "estimates": {
        "1777": {
          "interval": [
            7.596296968518761,
            13.028703031481239
          ],
          "mean": 10.3125,
          "standard_error": 0.44549152810452325
        },
        "5321": {
          "interval": [
            7.918562593518761,
            13.350968656481239
          ],
          "mean": 10.634765625,
          "standard_error": 0.44868083918954493
        },
        "8189": {
          "interval": [
            6.336531343518761,
            11.768937406481239
          ],
          "mean": 9.052734375,
          "standard_error": 0.43054221603753506
        }
      },
      "sampling": {
        "absolute_bound": 32,
        "additional_masks": 8868,
        "confidence": 0.95,
        "interval_method": "hoeffding",
        "permutations": 1024,
        "seed": 2026
      },
      "elapsed_ms": 4923.02,
      "source_unchanged": true,
      "database": "SQLite",
      "engine": "sql-witness 0.14.0-dev.1"
    }
  ]
};

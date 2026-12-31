const graphExamples = {
  "cases": {
    "graph": {
      "records": [
        [
          "orders",
          101
        ],
        [
          "orders",
          102
        ],
        [
          "refunds",
          104
        ],
        [
          "orders",
          103
        ]
      ],
      "cells": [
        {
          "column": "balance",
          "baseline": [
            "1000",
            "1000"
          ],
          "trials": [
            [
              {
                "result": "500"
              },
              null
            ],
            [
              {
                "result": null
              },
              {
                "result": null
              }
            ],
            [
              null,
              {
                "result": "1250"
              }
            ],
            [
              null,
              {
                "result": "250"
              }
            ]
          ],
          "solutions": []
        }
      ]
    },
    "graph-joint": {
      "records": [
        [
          "sales",
          11
        ],
        [
          "sales",
          12
        ],
        [
          "sales",
          13
        ],
        [
          "sales",
          14
        ]
      ],
      "cells": [
        {
          "column": "total",
          "baseline": [
            "140",
            "110"
          ],
          "trials": [
            [
              {
                "result": "80"
              },
              {
                "result": "50"
              }
            ],
            [
              {
                "result": "100"
              },
              {
                "result": "70"
              }
            ],
            [
              {
                "result": "115"
              },
              {
                "result": "85"
              }
            ],
            [
              {
                "result": "125"
              },
              {
                "result": "95"
              }
            ]
          ],
          "solutions": [
            {
              "ids": [
                0,
                2
              ],
              "values": [
                "55",
                "55"
              ]
            },
            {
              "ids": [
                1,
                2
              ],
              "values": [
                "75",
                "75"
              ]
            }
          ]
        },
        {
          "column": "flagged",
          "baseline": [
            "1",
            "0"
          ],
          "trials": [
            [
              null,
              null
            ],
            [
              null,
              null
            ],
            [
              {
                "result": "0"
              },
              null
            ],
            [
              null,
              null
            ]
          ],
          "solutions": [
            {
              "ids": [
                0,
                2
              ],
              "values": [
                "0",
                "0"
              ]
            },
            {
              "ids": [
                1,
                2
              ],
              "values": [
                "0",
                "0"
              ]
            }
          ]
        }
      ]
    },
    "parallel": {
      "records": [
        [
          "ledger",
          20000
        ],
        [
          "ledger",
          50001
        ],
        [
          "ledger",
          99997
        ],
        [
          "ledger",
          99998
        ],
        [
          "ledger",
          20001
        ],
        [
          "ledger",
          50002
        ],
        [
          "ledger",
          99999
        ],
        [
          "ledger",
          20003
        ],
        [
          "ledger",
          50004
        ],
        [
          "ledger",
          99994
        ]
      ],
      "cells": [
        {
          "column": "total",
          "baseline": [
            "100000",
            "100030"
          ],
          "trials": [
            [
              {
                "result": "99999"
              },
              {
                "result": "100029"
              }
            ],
            [
              {
                "result": "99999"
              },
              {
                "result": "100029"
              }
            ],
            [
              {
                "result": "99999"
              },
              {
                "result": "100029"
              }
            ],
            [
              {
                "result": "99999"
              },
              {
                "result": "100029"
              }
            ],
            [
              {
                "result": "99999"
              },
              {
                "result": "100029"
              }
            ],
            [
              {
                "result": "99999"
              },
              {
                "result": "100029"
              }
            ],
            [
              {
                "result": "99999"
              },
              {
                "result": "100029"
              }
            ],
            [
              {
                "result": "99999"
              },
              {
                "result": "100029"
              }
            ],
            [
              {
                "result": "99999"
              },
              {
                "result": "100029"
              }
            ],
            [
              {
                "result": "99999"
              },
              {
                "result": "100029"
              }
            ]
          ],
          "solutions": [
            {
              "ids": [
                0,
                1,
                2
              ],
              "values": [
                "99997",
                "99997"
              ]
            }
          ]
        }
      ]
    }
  },
  "runs": {
    "sqlite": {
      "pool": 100000,
      "minimum": 3,
      "retained": 10,
      "median_ms": {
        "1": 12030.64,
        "4": 5464.52
      },
      "repeats": 3
    },
    "sqlite_limit": {
      "pool": 262144,
      "minimum": 3,
      "retained": 10,
      "median_ms": {
        "1": 28488.68,
        "4": 15522.05
      },
      "repeats": 1
    }
  }
};

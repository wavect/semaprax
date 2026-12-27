# Historical HIR frame costs (#3313)

Status: offline diagnostic for #904. Both frozen images failed qualification.

Audience: compiler contributors and reviewers.

Run the following from the repository root with Python 3.10+ on Linux or macOS.
The commands use local receipts and require no compiler or network access.

```sh
python3 -IB scripts/opt904-matched-observation/frame_costs.py
python3 -IB -m unittest discover -s scripts/tests -p test_opt904_frame_costs.py
```

The [earlier registered log](../../docs/evidence/opt-legacy-20261227/registered-frame.log.gz)
provides the previously missing positive capacity sequences for 8446e3a17.
Its original observer missed every frame request. The
[registration replay](REGISTERED-OLD.md) checks the source bindings, full
and exact acquisitions, outcomes and graph digests against the earlier
[calls-last receipt](../../docs/evidence/opt-legacy-20261227/calls-last.json).
That same receipt supplies the full caller payments for both images and
the later requests and replacement bill for 1fc1dc11f. The later summary
retains no independent acquisition arrays or unit prices. The script checks
its complete pinned bytes and recomputes backing from the ordered requests.

## Signed differences in bytes

Each capacity includes the complete replacement allocation. Multiply the
sum of the requests by 224 bytes earlier and 144 later. Both alignments
were eight. The component change is later backing minus earlier backing
plus the later replacement bill for joins, views and finishes. The earlier
bill was zero. The caller change subtracts earlier from later for the
entire cold resolve, second validation and Drop. The caller already includes
the component charges. No separate credit is taken for removed type clones.

| Source | Sequence | Earlier backing | Later backing | Replacement | Component change | Caller change |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| deep_binary | same | 110,656 | 71,136 | 0 | -39,520 | -4,826,268 |
| tiny | same | 1,792 | 1,152 | 0 | -640 | +130,030 |
| witness | changed | 9,856 | 3,168 | 7,058 | +370 | +646,318 |
| guarded | same | 4,928 | 3,168 | 7,058 | +5,298 | +433,538 |
| never | same | 4,928 | 3,168 | 7,058 | +5,298 | +421,878 |
| mixed | same | 4,928 | 3,168 | 7,058 | +5,298 | +408,202 |
| borrowed (graph rejected) | changed | 13,440 | 7,488 | 22,116 | +16,164 | +2,051,254 |
| nested | same | 53,760 | 34,560 | 112,928 | +93,728 | +46,980,720 |
| variant_witness | same | 4,928 | 3,168 | 11,058 | +9,298 | +424,628 |
| generic_guard | same | 10,304 | 6,624 | 14,116 | +10,436 | +2,011,302 |

In eight of ten observations the replacement bill exceeded the reduction
in backing. Two ordered request sequences changed. The JSON includes both
sequences and the exact source and historical graph digests for every row.
Other compiler changes separate the revisions. The differences cannot isolate
the effect of #904 or establish a change in peak memory.

The strict reader must reject the duplicate ownership fields in the
`borrowed` graph. The separate frame reader recognizes the exact historical
rejection without selecting a field or exporting a graph. Matching digests
establish byte identity only. All ten rows describe historical observations.

Both original runs exited 101 with 60 of 66 records. At 67,108,864 bytes
`calls64` returned SPX-H006 in HIR validation in both images. The first
request refused was 48 with 22 remaining earlier, and 2,536 with 171
remaining later. The report retains both refusals separately. No complete
invoice is available for that fixture and no application admission follows.

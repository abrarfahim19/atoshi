## Training & Evaluation Report: `iter1-qwen3-0.6b`

| Metric | Base Student | Tuned Student | Teacher (`zai.glm-5.3`) | Gap Closed |
|---|---|---|---|---|
| `binary` (Exact Match) | 0.2416666667 | **0.875** | 0.946 | 89.9% |
| `llm-as-a-judge` | 0.2416666667 | 0.875 | — | — |
| `llm-as-a-judge-ref-free` | 0.2583333333 | 0.8916666667 | — | — |

### Per-Epoch Validation Metrics (`enable_trainer_internal_eval`)
| Epoch | Eval Binary Acc | Eval Loss | Eval Token Acc | Eval Entropy | Runtime (s) |
|---|---|---|---|---|---|
| 0 | **0.25** | 1.9240493774414062 | 0.7395833432674408 | 0.10022090887650847 | 5.3318 |
| 1.0 | **0.85** | 0.16005177795886993 | 0.9479166716337204 | 0.09980317484587431 | 2.8056 |
| 2.0 | **0.8833333333333333** | 0.17913967370986938 | 0.9609374925494194 | 0.03579828585498035 | 2.7034 |
| 3.0 | **0.8583333333333333** | 0.21686597168445587 | 0.953125 | 0.03181507217232138 | 3.1554 |

### Training Step Loss & Accuracy Trajectory
| Epoch | Train Loss | Mean Token Acc | Entropy | Learning Rate | Grad Norm |
|---|---|---|---|---|---|
| 0.15625 | 0.646503766377767 | 0.875 | 0.17744980305433272 | 0.0001866666666666667 | 2.008279323577881 |
| 0.3125 | 0.12648003896077473 | 0.9722222248713176 | 0.066464135547479 | 0.00019870502626379127 | 5.174142360687256 |
| 0.46875 | 0.05289237896601359 | 0.9861111164093017 | 0.05618020414064328 | 0.00019448296081386656 | 0.21952125430107117 |
| 0.625 | 0.06481053829193115 | 0.9902777870496114 | 0.02149764442195495 | 0.00018745267072719555 | 1.3573064804077148 |
| 0.78125 | 0.06831382910410563 | 0.981944453716278 | 0.0917126586039861 | 0.00017782311044016338 | 0.938992440700531 |
| 0.9375 | 0.06617412169774374 | 0.9861111164093017 | 0.019024231548731525 | 0.00016588048995514658 | 0.11432945728302002 |
| 1.09375 | 0.02847955028216044 | 0.9944444497426351 | 0.043895666611691316 | 0.00015197976810053544 | 0.6339121460914612 |
| 1.25 | 0.03139047026634216 | 0.9902777830759685 | 0.016734401633342107 | 0.00013653410243663952 | 2.6834099292755127 |
| 1.40625 | 0.011738401651382447 | 0.9958333373069763 | 0.013602320415278276 | 0.00012000256937760445 | 0.1657460778951645 |
| 1.5625 | 0.0015912553916374841 | 1.0 | 0.007134919675687949 | 0.00010287651951214674 | 0.06996648758649826 |
| 1.71875 | 0.021995617945988973 | 0.9972222248713175 | 0.006025025582251449 | 8.566497367056267e-05 | 0.00566898426041007 |
| 1.875 | 0.010549831390380859 | 0.9972222248713175 | 0.007898934608480583 | 6.887949379642893e-05 | 0.005835320800542831 |
| 2.03125 | 0.0035416541000207265 | 0.9986111124356588 | 0.004193819896318019 | 5.3018978291278633e-05 | 0.010490787215530872 |
| 2.1875 | 0.0017280771086613338 | 1.0 | 0.005427384485180179 | 3.85548337453519e-05 | 0.13007903099060059 |
| 2.34375 | 0.0018488547454277675 | 0.9986111124356588 | 0.0030870013191209487 | 2.5916963780565894e-05 | 0.0038404439110308886 |
| 2.5 | 0.001630408689379692 | 0.9986111124356588 | 0.00297828249555702 | 1.5480991445620542e-05 | 0.0013197450898587704 |
| 2.65625 | 0.0012027973930040996 | 1.0 | 0.0032614443140725293 | 7.557094939494325e-06 | 0.07012078166007996 |
| 2.8125 | 0.00023713395930826663 | 1.0 | 0.001720759633462876 | 2.380788488200658e-06 | 0.007008076179772615 |
| 2.96875 | 0.0004356863598028819 | 1.0 | 0.0022076341536982607 | 1.0592238578892577e-07 | 0.0017843996174633503 |

### Accuracy by Decision Slice
| Slice | Correct / Total | Accuracy |
|---|---|---|
| Context-Aware Twin Ask (4-way) | 21/24 | **87.5%** |
| Task Intent (8-way) | 66/72 | **91.7%** |
| Unknown-Site Category (9-way) | 18/24 | **75.0%** |

### Remaining Errors (15 / 120)
- Row 9 (Task Intent (8-way)): gold `G` vs pred `E` — `Evidence: [Brave github.com/search?q=* 'LOCAL_PEERPID rust getsockopt macos' 55s keys=26 clicks=8 scroll=70% w`
- Row 12 (Task Intent (8-way)): gold `G` vs pred `A` — `Evidence: [Brave scholar.google.com/scholar?q=* 'implicit feedback dwell time calibration Hu Koren' 48s keys=3`
- Row 14 (Task Intent (8-way)): gold `F` vs pred `H` — `Evidence: [Brave google.com/search?q=* 'best night train Berlin to Zurich sleeper cabin' 24s keys=29 clicks=4 `
- Row 15 (Unknown-Site Category (9-way)): gold `H` vs pred `C` — `Evidence: [Brave fly.io/dashboard/* 'atoshi-relay · Machines · Fly.io' 140s keys=12 clicks=9 scroll=55% words=`
- Row 17 (Context-Aware Twin Ask (4-way)): gold `A` vs pred `C` — `Evidence: {topics: [iOS & macOS Dev 50%, Minimalist UI 30%, Ramen 15%], formats: [Docs 40%, Code 35%], task_in`
- Row 19 (Context-Aware Twin Ask (4-way)): gold `D` vs pred `C` — `Evidence: {topics: [Calibration & Uncertainty 45%, Small Models 35%, Jazz Piano 15%], formats: [Article 55%, C`
- Row 28 (Unknown-Site Category (9-way)): gold `E` vs pred `D` — `Evidence: [Brave grafana.internal.corp/d/* 'API p99 Latency & Error Budget' 165s keys=4 clicks=11 scroll=60% w`
- Row 32 (Unknown-Site Category (9-way)): gold `E` vs pred `A` — `Evidence: [Brave restofworld.org/*/* 'How Southeast Asia couriers built custom dispatch tools' 220s keys=0 cli`
- Row 35 (Context-Aware Twin Ask (4-way)): gold `A` vs pred `C` — `Evidence: {topics: [Distributed Systems 45%, Formula 1 25%, Baking 20%], formats: [Video 45%, Article 40%], ta`
- Row 60 (Unknown-Site Category (9-way)): gold `D` vs pred `E` — `Evidence: [Brave raycast.com/store 'Raycast Store — Productivity Extensions' 95s keys=8 clicks=7 scroll=68% wo`


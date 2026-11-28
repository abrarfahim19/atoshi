## Training & Evaluation Report: `iter3-qwen3-0.6b-2ep`

| Metric | Base Student | Tuned Student | Teacher (`zai.glm-5.3`) | Gap Closed |
|---|---|---|---|---|
| `binary` (Exact Match) | 0.2416666667 | **0.9** | 0.946 | 93.5% |
| `llm-as-a-judge` | 0.2416666667 | 0.9 | — | — |
| `llm-as-a-judge-ref-free` | 0.2666666667 | 0.925 | — | — |

### Per-Epoch Validation Metrics (`enable_trainer_internal_eval`)
| Epoch | Eval Binary Acc | Eval Loss | Eval Token Acc | Eval Entropy | Runtime (s) |
|---|---|---|---|---|---|
| 0 | **0.25** | 1.9240493774414062 | 0.7395833432674408 | 0.10022090887650847 | 8.4043 |
| 1.0 | **0.8916666666666667** | 0.14126719534397125 | 0.9609375074505806 | 0.04695628583431244 | 2.636 |
| 2.0 | **0.8916666666666667** | 0.11841332167387009 | 0.9609375074505806 | 0.04061624384485185 | 2.5769 |

### Training Step Loss & Accuracy Trajectory
| Epoch | Train Loss | Mean Token Acc | Entropy | Learning Rate | Grad Norm |
|---|---|---|---|---|---|
| 0.10294117647058823 | 0.7327515738351005 | 0.8526785842009953 | 0.20311871117779187 | 0.00018571428571428572 | 1.646776556968689 |
| 0.20588235294117646 | 0.24076175689697266 | 0.9479166695049831 | 0.10600639680134398 | 0.00019874971226068415 | 3.312732696533203 |
| 0.3088235294117647 | 0.1200625044958932 | 0.9598214243139539 | 0.13645336351224355 | 0.00019464397731576094 | 3.0665409564971924 |
| 0.4117647058823529 | 0.07108842475073678 | 0.9776785714285714 | 0.054656396486929486 | 0.00018779441132373362 | 2.5787951946258545 |
| 0.5147058823529411 | 0.08685928583145142 | 0.973214294229235 | 0.060085350780614784 | 0.00017839959059512016 | 1.9548063278198242 |
| 0.6176470588235294 | 0.05439309562955584 | 0.9895833390099662 | 0.03366778877430728 | 0.00016673188112222394 | 0.9574248194694519 |
| 0.7205882352941176 | 0.05790733865329197 | 0.9821428656578064 | 0.053228977269359996 | 0.00015312954239506533 | 0.3913632333278656 |
| 0.8235294117647058 | 0.03323232701846531 | 0.9910714328289032 | 0.029254674961391305 | 0.00013798692089369855 | 4.161779880523682 |
| 0.9264705882352942 | 0.022185057401657104 | 0.9940476247242519 | 0.017616658305217112 | 0.00012174301755815571 | 0.27691930532455444 |
| 1.0294117647058822 | 0.05167900238718305 | 0.9895833347524915 | 0.018045171845837364 | 0.00010486876067740252 | 0.008773251436650753 |
| 1.1323529411764706 | 0.02314525842666626 | 0.9940476247242519 | 0.018231264115976437 | 8.785335316999078e-05 | 1.7816745042800903 |
| 1.2352941176470589 | 0.031675928405353 | 0.9955357185431889 | 0.030794203281402588 | 7.119009006347625e-05 | 0.1715030074119568 |
| 1.3382352941176472 | 0.008025516356740679 | 0.9955357185431889 | 0.020829362395618643 | 5.536205733918007e-05 | 0.04104926809668541 |
| 1.4411764705882353 | 0.011924155056476593 | 0.9970238123621259 | 0.01863330033873873 | 4.0828126748218654e-05 | 0.050296634435653687 |
| 1.5441176470588234 | 0.010812102683952876 | 0.998511906181063 | 0.010628757000501667 | 2.800965262420043e-05 | 0.017628246918320656 |
| 1.6470588235294117 | 0.00479927339724132 | 0.998511906181063 | 0.011599747946352832 | 1.7278256366347035e-05 | 0.005535872187465429 |
| 1.75 | 0.023443590317453657 | 0.9940476204667773 | 0.012787920921774847 | 8.945052734056581e-06 | 0.9725624918937683 |
| 1.8529411764705883 | 0.012400582432746887 | 0.9955357185431889 | 0.009813461918383837 | 3.2516302942574793e-06 | 0.004620817955583334 |
| 1.9558823529411766 | 0.007084956126553672 | 0.9970238123621259 | 0.009484083940541106 | 3.630475081181861e-07 | 1.073002576828003 |

### Accuracy by Decision Slice
| Slice | Correct / Total | Accuracy |
|---|---|---|
| Context-Aware Twin Ask (4-way) | 23/24 | **95.8%** |
| Task Intent (8-way) | 66/72 | **91.7%** |
| Unknown-Site Category (9-way) | 19/24 | **79.2%** |

### Remaining Errors (12 / 120)
- Row 8 (Unknown-Site Category (9-way)): gold `F` vs pred `C` — `Evidence: [Brave 3blue1brown.com/lessons/* 'Attention in Transformers, visually explained' 280s keys=0 clicks=`
- Row 9 (Task Intent (8-way)): gold `G` vs pred `B` — `Evidence: [Brave github.com/search?q=* 'LOCAL_PEERPID rust getsockopt macos' 55s keys=26 clicks=8 scroll=70% w`
- Row 12 (Task Intent (8-way)): gold `G` vs pred `A` — `Evidence: [Brave scholar.google.com/scholar?q=* 'implicit feedback dwell time calibration Hu Koren' 48s keys=3`
- Row 14 (Task Intent (8-way)): gold `F` vs pred `H` — `Evidence: [Brave google.com/search?q=* 'best night train Berlin to Zurich sleeper cabin' 24s keys=29 clicks=4 `
- Row 15 (Unknown-Site Category (9-way)): gold `H` vs pred `D` — `Evidence: [Brave fly.io/dashboard/* 'atoshi-relay · Machines · Fly.io' 140s keys=12 clicks=9 scroll=55% words=`
- Row 17 (Context-Aware Twin Ask (4-way)): gold `A` vs pred `D` — `Evidence: {topics: [iOS & macOS Dev 50%, Minimalist UI 30%, Ramen 15%], formats: [Docs 40%, Code 35%], task_in`
- Row 22 (Task Intent (8-way)): gold `D` vs pred `F` — `Evidence: [Brave duckduckgo.com/?q=* 'hyprland ext-idle-notify-v1 wayland protocol' 19s keys=31 clicks=3 scrol`
- Row 28 (Unknown-Site Category (9-way)): gold `E` vs pred `D` — `Evidence: [Brave grafana.internal.corp/d/* 'API p99 Latency & Error Budget' 165s keys=4 clicks=11 scroll=60% w`
- Row 32 (Unknown-Site Category (9-way)): gold `E` vs pred `D` — `Evidence: [Brave restofworld.org/*/* 'How Southeast Asia couriers built custom dispatch tools' 220s keys=0 cli`
- Row 50 (Task Intent (8-way)): gold `B` vs pred `C` — `Evidence: [Brave github.com/org/atoshi/issues/new 'Proposal: Hash-chained consent ledger specification' 210s k`


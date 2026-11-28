## Training & Evaluation Report: `iter1-qwen3.5-0.8b`

| Metric | Base Student | Tuned Student | Teacher (`zai.glm-5.3`) | Gap Closed |
|---|---|---|---|---|
| `binary` (Exact Match) | 0.3833333333 | **0.85** | 0.946 | 82.9% |
| `llm-as-a-judge` | 0.3833333333 | 0.85 | — | — |
| `llm-as-a-judge-ref-free` | 0.3916666667 | 0.8583333333 | — | — |

### Per-Epoch Validation Metrics (`enable_trainer_internal_eval`)
| Epoch | Eval Binary Acc | Eval Loss | Eval Token Acc | Eval Entropy | Runtime (s) |
|---|---|---|---|---|---|
| 0 | **0.475** | 0.534458577632904 | 0.828125 | 0.4026634618639946 | 59.5027 |
| 1.0 | **0.8833333333333333** | 0.176588773727417 | 0.9609374925494194 | 0.06328773032873869 | 4.829 |
| 2.0 | **0.875** | 0.2536849081516266 | 0.9583333283662796 | 0.0266744444379583 | 4.9097 |
| 3.0 | **0.8416666666666667** | 0.294955313205719 | 0.9453124925494194 | 0.021077618119306862 | 4.8662 |

### Training Step Loss & Accuracy Trajectory
| Epoch | Train Loss | Mean Token Acc | Entropy | Learning Rate | Grad Norm |
|---|---|---|---|---|---|
| 0.15625 | 0.1881887435913086 | 0.949999992052714 | 0.1684286568934719 | 0.0001866666666666667 | 9.985103607177734 |
| 0.3125 | 0.10925336678822835 | 0.9805555582046509 | 0.04415437091762821 | 0.00019870502626379127 | 3.941708564758301 |
| 0.46875 | 0.03515788714090983 | 0.9902777791023254 | 0.03565184532975157 | 0.00019448296081386656 | 10.743910789489746 |
| 0.625 | 0.11989692846934001 | 0.9763888915379842 | 0.08278204095549882 | 0.00018745267072719555 | 0.1890282928943634 |
| 0.78125 | 0.17531331380208334 | 0.9722222288449606 | 0.05006663588186105 | 0.00017782311044016338 | 6.884409427642822 |
| 0.9375 | 0.07698326110839844 | 0.9847222288449605 | 0.050098904470602675 | 0.00016588048995514658 | 0.24552063643932343 |
| 1.09375 | 0.047710053126017254 | 0.9902777830759685 | 0.05208574732144674 | 0.00015197976810053544 | 2.494828701019287 |
| 1.25 | 0.033771705627441403 | 0.9944444457689922 | 0.023557707853615283 | 0.00013653410243663952 | 0.009540960192680359 |
| 1.40625 | 0.06293983459472656 | 0.9916666746139526 | 0.022091173753142356 | 0.00012000256937760445 | 3.399522304534912 |
| 1.5625 | 0.020656585693359375 | 0.9972222248713175 | 0.0230954938257734 | 0.00010287651951214674 | 0.4029551148414612 |
| 1.71875 | 0.023388713598251343 | 0.9944444497426351 | 0.016467237627754608 | 8.566497367056267e-05 | 0.028241587802767754 |
| 1.875 | 0.028635903199513753 | 0.9944444457689922 | 0.013362924475222826 | 6.887949379642893e-05 | 0.019844572991132736 |
| 2.03125 | 0.006121295193831126 | 0.9986111124356588 | 0.013521361071616412 | 5.3018978291278633e-05 | 1.9773483276367188 |
| 2.1875 | 0.005726851522922516 | 0.9986111124356588 | 0.01057632224013408 | 3.85548337453519e-05 | 0.25227266550064087 |
| 2.34375 | 0.015328226486841838 | 0.9972222248713175 | 0.007934578197697799 | 2.5916963780565894e-05 | 0.012595387175679207 |
| 2.5 | 0.01475394368171692 | 0.9972222248713175 | 0.007730815233662725 | 1.5480991445620542e-05 | 0.012342448346316814 |
| 2.65625 | 0.0008859829356273015 | 1.0 | 0.007166337966918945 | 7.557094939494325e-06 | 0.015728306025266647 |
| 2.8125 | 0.0005747072398662567 | 1.0 | 0.005072275766481956 | 2.380788488200658e-06 | 0.007604820653796196 |
| 2.96875 | 0.0006935222695271174 | 1.0 | 0.0059345828058818976 | 1.0592238578892577e-07 | 0.09558393061161041 |

### Accuracy by Decision Slice
| Slice | Correct / Total | Accuracy |
|---|---|---|
| Context-Aware Twin Ask (4-way) | 20/24 | **83.3%** |
| Task Intent (8-way) | 64/72 | **88.9%** |
| Unknown-Site Category (9-way) | 18/24 | **75.0%** |

### Remaining Errors (18 / 120)
- Row 9 (Task Intent (8-way)): gold `G` vs pred `B` — `Evidence: [Brave github.com/search?q=* 'LOCAL_PEERPID rust getsockopt macos' 55s keys=26 clicks=8 scroll=70% w`
- Row 10 (Task Intent (8-way)): gold `A` vs pred `F` — `Evidence: [iTerm2 native 'lldb target/debug/atoshi — EXC_BAD_ACCESS' 90s keys=44 clicks=3 scroll=0% words=0 ->`
- Row 12 (Task Intent (8-way)): gold `G` vs pred `A` — `Evidence: [Brave scholar.google.com/scholar?q=* 'implicit feedback dwell time calibration Hu Koren' 48s keys=3`
- Row 14 (Task Intent (8-way)): gold `F` vs pred `H` — `Evidence: [Brave google.com/search?q=* 'best night train Berlin to Zurich sleeper cabin' 24s keys=29 clicks=4 `
- Row 17 (Context-Aware Twin Ask (4-way)): gold `A` vs pred `C` — `Evidence: {topics: [iOS & macOS Dev 50%, Minimalist UI 30%, Ramen 15%], formats: [Docs 40%, Code 35%], task_in`
- Row 19 (Context-Aware Twin Ask (4-way)): gold `D` vs pred `C` — `Evidence: {topics: [Calibration & Uncertainty 45%, Small Models 35%, Jazz Piano 15%], formats: [Article 55%, C`
- Row 22 (Task Intent (8-way)): gold `D` vs pred `F` — `Evidence: [Brave duckduckgo.com/?q=* 'hyprland ext-idle-notify-v1 wayland protocol' 19s keys=31 clicks=3 scrol`
- Row 32 (Unknown-Site Category (9-way)): gold `E` vs pred `C` — `Evidence: [Brave restofworld.org/*/* 'How Southeast Asia couriers built custom dispatch tools' 220s keys=0 cli`
- Row 47 (Context-Aware Twin Ask (4-way)): gold `B` vs pred `D` — `Evidence: {topics: [Linux Desktop 45%, Wayland 30%, Mechanical Keyboards 20%], formats: [Docs 45%, Thread 35%]`
- Row 50 (Task Intent (8-way)): gold `B` vs pred `C` — `Evidence: [Brave github.com/org/atoshi/issues/new 'Proposal: Hash-chained consent ledger specification' 210s k`


# Browser extension (Sensor)

MV3, plain JS, no build step: load this folder unpacked in Brave (`brave://extensions` → Developer mode). It reaches the app through native messaging (`atoshi native-host`) and sends one summary per page; the x.com adapter sends one per Episode.

Design: [capture research §3](../docs/research/capture.md) and, for x.com, [X Mirror research §4](../docs/research/x-mirror.md).

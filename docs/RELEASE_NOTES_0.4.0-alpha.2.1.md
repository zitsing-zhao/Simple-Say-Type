# Simple Say Type 0.4.0-alpha.2.1 (Windows, CPU)

## Fixed: native capture cancelled every recording on some microphones

With **Native capture (experimental)** on, some built-in microphone arrays failed at once with **Recording interrupted. Nothing was inserted. Please say it again.** Windows marks the first audio packet of these microphones as a possible gap, and the app took that for lost speech. That mark is now ignored on the first packet only. A gap reported later still cancels the recording.

Everything else is as in 0.4.0-alpha.2. Native capture stays off by default and has no noise suppression.

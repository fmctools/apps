Storage shows the writable space available on the watch, with a segmented usage bar and sizes for installed
apps, the App Loader, watch faces and other files. System storage lists firmware and resource reservations
separately from free file space.

Tap a category for details. The crown scrolls, the crown button goes back, and Refresh scans again. The app is
read-only: it does not delete files, remove apps or change firmware. File sizes are logical lengths;
filesystem allocation and metadata can make occupied space larger. Incomplete scans are labelled rather than
presented as complete totals.

## Requirements

CMF Watch Pro 2 or Watch 3 Pro running compatible patched firmware and an App Loader providing
storage-inspection service v1 and model-correct stock fonts. Use the current loader for the watch model.
No phone connection is needed. The same app uses each model's live partition table and writable-volume statistics.

The overview covers the SDK's `/NAND:` app/file volume. The WP3 recording volume (`res_f`, mounted at `/NAND2:`) has its own live used/free breakdown when the loader supports volume queries. Older loaders show its reserved capacity and an update message. Recording contents are never read, and this free space is not added to app storage.

Profile capacities are shown only for
exactly matched reference layouts and do not identify the NAND manufacturer. Unknown layouts retain live
partition reservations without an inferred chip size.

WP3 partition and filesystem research includes physical-device dumps contributed by
[ypx13](https://github.com/ypx13). The app does not embed that device's files or usage values.

Watch 3 Pro requires a loader with model-specific LVGL font paths and the WP3 storage-inspection backend enabled. Earlier WP3 loaders return an unsupported-service response. No separate app package is required for the two models; the app does not call stock firmware addresses directly.

On the verified WP3 1.0.1.77 reference layout, System storage also identifies factory,
factory-writable and user settings, panic logs, runtime logs and crash storage separately.
Health & records opens a four-page list of the 15 stock binary-record groups, including
health, GPS, motion, schedules, tracking and AI-coach course records. Group details show
reserved capacity, slot geometry and offsets. They do not read personal history or report
records in use. The 128 KiB outside the configured record table is not presented as free space.

Reference-specific details are hidden on layouts that do not exactly match the verified
partition boundaries. This does not identify the flash manufacturer or establish physical
recovery behavior. No additional filesystem or raw-flash API is required.

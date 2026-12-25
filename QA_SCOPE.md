# Isolated rust-glass QA fixture

This branch is a stand-alone one-off QA snapshot of only the openly licensed vendor/rust-glass subtree from upstream Rustify commit e94676ac967fa34ca349b3aa53109e76935d448f. The source subtree SHA is 84f0f8744db2e726905e4e837538483bddccbd17. Its src SHA is c7383719bb6d22ee7ac2cd4bb4e72e76f8ba8bcb.

No Rustify application modules, service integration, audio, user credentials, media content or installer/release workflow are part of this tree. Only synthetic labels/images are used. Cargo.lock is restricted to the transitive rust-glass dependency closure in the original pinned lock; no unpinned resolution fallback. A pass of the Win32 fixture denotes a synthetic native window and verified resize/layout geometry, not a full-client visual QA or input/keyboard test. The two separately selected GPU tests are offscreen only.

Do not merge this isolated snapshot into the application branch. No releases or binaries are published. Only QA logs are retained for 7 days.

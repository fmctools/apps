## Summary

<!-- Explain the purpose of this PR, the problem being solved, and any relevant context. -->

- **App / area:** `apps/<name>` <!-- or figos/<id>, crates/..., settings-ui/, SDK bump, docs -->
- **Version change:** `x.y.z` → `x.y.z` <!-- required for app changes except settings.html-only updates -->

## Type of change

- [ ] New app
- [ ] Update to an existing app
- [ ] `settings.html`-only change
- [ ] figOS app (`figos/<id>/`)
- [ ] Shared crate / settings kit / tooling / docs
- [ ] Remove an app
- [ ] Other (please describe):

## Screenshots / GIFs

<!-- Include screenshots or GIFs for UI changes (watch screens, masked circle) and iOS/Android light & dark captures if settings.html changed. -->

## Testing

<!-- Say what ran where and record key results. -->

## Checklist

### Scope, git, and listing

- [ ] One app per PR (SDK bumps in their own PR)
- [ ] For a new app: It's not a copy of an existing app, if it is, explain why it is different and why it is needed.
- [ ] Raised `version` in `store.toml` (unless only `settings.html` changed)
- [ ] `store.md` accurately describes behavior and includes `## Requirements`

### UI and settings page (if applicable)

- [ ] Uses native components from `crates/cmf-look` (`docs/components.md`), or declares `custom_ui = "game" | "face" | "drawing"` in `store.toml` with justification
- [ ] `settings.html` uses only `fmc-*` web components (`docs/settings.md`) with the generated kit section untouched
- [ ] `settings.html` has no custom styles, no external loads, uses `fmc.setHeader` for tokens/passwords, and notes that saved data crosses Bluetooth
- [ ] If `settings-ui/` changed: ran `scripts/settings kit` and committed the updated kit and test changes

### Verification

- [ ] Verified in the emulator or on a watch (with the owner's feedback if tested on hardware)
- [ ] Contributions are MIT-licensed

### Additional Notes

<!-- Add any notes if you want to let the reviewers know about -->

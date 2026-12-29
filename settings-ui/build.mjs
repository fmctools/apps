// Builds the kit of settings pages (docs/settings.md): src/*.svelte to web components, with src/settings.js and
// src/kit.css, into the kit part of templates/settings.html. `scripts/settings kit` runs it.
import { readFileSync, writeFileSync } from "node:fs"
import { svelte } from "@sveltejs/vite-plugin-svelte"
import { build } from "vite"

const TEMPLATE = new URL("../templates/settings.html", import.meta.url)
const KIT = /<!-- kit:.*?<!-- \/kit -->\n/s

const [{ output }] = await build({
  root: import.meta.dirname,
  configFile: false,
  logLevel: "warn",
  plugins: [svelte({ configFile: false, compilerOptions: { customElement: true } })],
  build: {
    write: false,
    target: ["safari17", "chrome120"], // FMC Companion's oldest: iOS 17, and Android's WebView, which updates by itself
    lib: { entry: "src/kit.js", formats: ["iife"], name: "kit", fileName: "kit", cssFileName: "kit" },
  },
})
const js = output.find(f => f.type == "chunk").code.trim()
const css = output.find(f => f.fileName.endsWith(".css")).source.trim()
// "<!--" and then "<script" inside a script would keep its </script> from closing it
if (/<\/?script/i.test(js)) throw new Error("the kit's script has a script tag in it")

const kit = `<!-- kit: the shared look, components and Save of every settings page, docs/settings.md. Built from settings-ui/: don't edit it here. A new page is written in its fmc-… elements -->
<style>${css}</style>
<script>${js}</script>
<!-- /kit -->
`
writeFileSync(TEMPLATE, readFileSync(TEMPLATE, "utf8").replace(KIT, () => kit))
console.log(`templates/settings.html: ${(kit.length / 1024).toFixed(1)} KiB of kit`)

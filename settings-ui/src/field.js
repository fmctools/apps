// What the field components share. They have no shadow root: the native control inside is found by settings.js, the
// form and its label as if the page had it, and kit.css styles both.

const DATA = ["bytes", "lines", "unit", "off", "header", "prefix", "for", "host"]
const OWN = ["id", "class", "hidden", "label", "detail"]

/** Gives the control its element's attributes, so `required`, `min`, `placeholder`… work as on the native one. */
export const attributes = element => control => {
  for (const { name, value } of element.attributes) {
    if (!OWN.includes(name)) control.setAttribute(DATA.includes(name) ? `data-${name}` : name, value)
  }
}

/** The element stands for its control in a page's script: `url.value`, and the `field` of an error. */
export const field = Element => class extends Element {
  get control() { return this.querySelector("input:checked[type=radio]") ?? this.querySelector("input, select, textarea") }
  get value() { return this.control.value }
  set value(v) {
    if (this.control.type == "radio") this.querySelectorAll("input").forEach(r => r.checked = r.value == v)
    else this.control.value = v
    this.control.dispatchEvent(new Event("show")) // for what is drawn from the value
  }
  get checked() { return this.control.checked }
  set checked(v) { this.control.checked = v }
}

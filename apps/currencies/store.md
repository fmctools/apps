What a price is in your money, and in up to seven others at the same time.

- **Tap the first card** to change the amount: tap a digit, turn the crown, tap the check.
- **Tap another currency** to make it the one the amount is in. "100 USD" becomes "100 EUR", and the rest follows.

Pick the currencies on your phone: in FMC Companion, open Apps, Currencies, Settings and tap **Choose currencies**.
Search by name or code, take up to eight, drag them into your order. Tap one in the list to find its switch and take it
off. About 160 currencies are there, gold, silver and the big cryptocurrencies too. Until you pick some, the watch shows
the US dollar, the euro, the British pound and the Japanese yen.

The first time, the watch says "Allow in FMC Companion": open the app's page there and allow requests to
`api.frankfurter.dev`.

Long-press **Currencies** in Apps and choose **Add widget** for a card with the amount and what it is in the next two
currencies.

## The rates

They come from [Frankfurter](https://frankfurter.dev), which collects the daily reference rates of central banks. The
first card says which day they're from. A bank or a card adds its own margin, so what you pay will differ a little. This
isn't for trading: crypto rates are a day old too.

The watch keeps the last rates and works without the phone. It asks for new ones when you open the app and every hour
while it's shown. The widget card shows the last rates the app got; it doesn't refresh while the app is closed.

The codes of your currencies go over Bluetooth, where someone nearby could read them. The amount stays on the watch.

## Requirements

- An up-to-date **FMC Companion** (iOS or Android, [github.com/fmctools/companion](https://github.com/fmctools/companion))
  with internet access, for the rates and to pick the currencies.
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-15 or later).

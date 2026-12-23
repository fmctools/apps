Stock indices and crypto prices on the wrist: the S&P 500, Nasdaq, Dow Jones, DAX, FTSE 100 and Nikkei 225, and
Bitcoin, Ethereum and Solana in US dollars. Each row has the price and the change since the last close (24 hours for
the coins), green up and red down. Turn the crown to scroll, tap **Refresh** to ask again now.

Tap a row to pin it. Long-press **Markets** in Apps and choose **Add page** for the pinned one in big type with four
others under it, one swipe from the watch face (tap one of them to pin it instead), or **Add widget** for a card with
the pinned one's price and change and Bitcoin's (the S&P 500's when Bitcoin is pinned).

The watch asks the phone when you open the app or the page and every 5 minutes while it's shown, and keeps the last
prices, so it opens at once without the phone and shows when they're from ("Stale" after half an hour). The prices
don't refresh while the app is closed: the widget card shows the last ones the app or its page got. Index prices come
from Yahoo Finance and can be delayed by the exchange; coin prices come from CoinGecko.

Times show as 24-hour (Updated 14:05). For 12-hour (Updated 2:05 PM), open Markets' settings in FMC Companion
and pick 12-hour.


The first time, the watch says "Allow on phone": open FMC Companion, Apps, Markets, and allow both web sites it asks
for. The watch only fetches public prices; nothing about you goes over Bluetooth.

## Requirements

- A phone with **FMC Companion** (iOS or Android, [github.com/fmctools/companion](https://github.com/fmctools/companion)),
  paired with the watch. In its Apps tab, allow Markets to reach `http:query1.finance.yahoo.com` (indices) and
  `http:api.coingecko.com` (coins).
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-13 or later; 2026-11-15 or later for the page and the widget).

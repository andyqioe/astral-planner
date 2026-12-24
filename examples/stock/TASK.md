We need a small stock reservation tool in Rust for our shop. Checkout reserves stock when a customer starts to pay, and confirms it when the payment succeeds. It replaces a spreadsheet macro that sold the same last item twice, so never overselling is the whole point. State lives in one SQLite file. Use `rusqlite` with the `bundled` feature; add another crate only when it clearly earns its place. This will be built over several sessions by different people.

The binary is `stock`, built with `cargo build --release`. The checkout servers start one process per command, and up to 50 can run at the same moment. None of them may fail only because another one is running.

Commands (each also takes `--now EPOCH_SECONDS`, which replaces the clock):

- `stock --db FILE receive SKU QTY` adds stock to a SKU, and creates the SKU if it is new.
- `stock --db FILE reserve ORDER SKU=QTY [SKU=QTY ...]` holds every line for the order, or none of them. A hold lasts 900 seconds: a hold made at T no longer counts at T+900. When something is short, print each short SKU on stderr and exit non-zero.
- `stock --db FILE confirm ORDER` turns a hold into a sale, and the stock leaves the shelf.
- `stock --db FILE cancel ORDER` releases a hold.
- `stock --db FILE levels` prints `SKU<TAB>ON_HAND<TAB>HELD<TAB>AVAILABLE` per SKU, sorted by SKU. Available is on hand minus held.
- `stock --db FILE order ORDER` prints the status (`held`, `confirmed`, `cancelled` or `expired`) on the first line, then `SKU<TAB>QTY` per line, sorted by SKU.
- `stock --db FILE history SKU` prints every change to the on-hand count, oldest first, as `EPOCH<TAB>KIND<TAB>CHANGE<TAB>ORDER`. KIND is `received` or `confirmed`, CHANGE is signed (`+5`, `-2`), and ORDER is `-` for received stock. The changes always add up to the on-hand count.

Checkout retries commands after a network error, so repeats are normal. Reserving a held or confirmed order again with the same lines succeeds and changes nothing; it does not extend the hold. With different lines it is refused. Confirming a confirmed order again, or cancelling a cancelled order again, succeeds and changes nothing. Confirming an expired or cancelled order is refused, and so is cancelling a confirmed one. Cancelling an expired order succeeds, and its status becomes `cancelled`. An expired or cancelled order can be reserved again, with any lines, and gets a fresh hold.

Quantities are whole numbers above zero. A bad quantity, the same SKU twice in one reserve, an unknown SKU or an unknown order is refused. Anything refused exits non-zero with a one-line reason on stderr (one line per short SKU) and changes nothing.

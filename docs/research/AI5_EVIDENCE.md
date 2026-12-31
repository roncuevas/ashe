# AI-5 evidence: examples, raw results and scripts

Companion of [`AI_NATIVE_AI5_DESIGN.md`](../AI_NATIVE_AI5_DESIGN.md). Measured on macOS ARM64 with an `ashe` release build of `main` after #210. Tokenizers: `cl100k_base` and `o200k_base` (tiktoken 0.14.0, `encode_ordinary`), `Qwen/Qwen2.5-Coder-7B-Instruct` at the revision and SHA-256 of `benchmarks/tokenizer-lock.json` (tokenizers 0.23.3, no special tokens). They are proxies, not the counters of commercial models.

## 1. Programs and their representations

`types`, `ownership`, `concurrency` and `interop` were checked and run with the compiler. **Minimal** is checked to give the same tokens and AST. **Renamed** is the G1 word table applied to every token: a size estimate, not a parseable grammar (it also drops `case` in `switch`). **Addressed** is candidate C2: the minimal form with a handle before each declaration and statement; handles mean nothing outside the response.

Tokens (`cl100k_base`):

| Program | Current | No indentation | Minimal | Renamed | Addressed |
|---|---|---|---|---|---|
| types | 240 | 216 | 176 | 171 | 227 |
| ownership | 247 | 215 | 183 | 181 | 247 |
| concurrency | 136 | 117 | 105 | 104 | 139 |
| interop | 73 | 69 | 56 | 56 | 76 |
| errors | 111 | 95 | 83 | 78 | 109 |

Totals of the five: `cl100k` 807, 712, 603, 590, 798; `o200k` 808, 713, 609, 596, 805; Qwen 812, 717, 608, 595, 849.

### Types, protocols, generics, patterns, optionals (`types.ashe`)

Current:

```ashe
typealias Id = Int

protocol Identifiable {
    var id: Int { get }
}

struct User: Identifiable {
    id: Id,
    name: String,
}

enum Shape {
    case square(Int)
    case rectangle(Int, Int)
    case unknown
}

fn idOf<T: Identifiable>(value: T) -> Int = value.id

fn area(of shape: Shape) -> Int {
    switch shape {
    case .square(side):
        return side * side
    case .rectangle(width, height):
        return width * height
    default:
        return 0
    }
}

fn swap(pair: (Int, String)) -> (String, Int) {
    return (pair.1, pair.0)
}

fn main() {
    const user = User(id: 7, name: "Ada")
    const (label, number) = swap((idOf(user), user.name))
    print("\(label) \(number)")
    const missing: Int? = nil
    if const value = missing {
        print(value)
    } else {
        print(missing ?? area(of: Shape.rectangle(2, 3)))
    }
}
```

Minimal:

```text
typealias Id=Int protocol Identifiable{var id:Int{get}}struct User:Identifiable{id:Id,name:String,}enum Shape{case square(Int)case rectangle(Int,Int)case unknown}fn idOf<T:Identifiable>(value:T)->Int=value.id fn area(of shape:Shape)->Int{switch shape{case.square(side):return side*side case.rectangle(width,height):return width*height default:return 0}}fn swap(pair:(Int,String))->(String,Int){return(pair.1,pair.0)}fn main(){const user=User(id:7,name:"Ada")const(label,number)=swap((idOf(user),user.name))print("\(label) \(number)")const missing:Int?=nil if const value=missing{print(value)}else{print(missing??area(of:Shape.rectangle(2,3)))}}
```

Renamed (G1 size estimate):

```text
typealias Id=Int protocol Identifiable{var id:Int{get}}struct User:Identifiable{id:Id,name:String,}E Shape{square(Int)rectangle(Int,Int)unknown}f idOf<T:Identifiable>(value:T)>Int=value.id f area(of shape:Shape)>Int{switch shape{.square(side):<side*side.rectangle(width,height):<width*height default:<0}}f swap(pair:(Int,String))>(String,Int){<(pair.1,pair.0)}f main(){c user=User(id:7,name:"Ada")c(label,number)=swap((idOf(user),user.name))print("\(label) \(number)")c missing:Int?=nil?c value=missing{print(value)}else{print(missing??area(of:Shape.rectangle(2,3)))}}
```

Addressed (C2):

```text
@1 typealias Id=Int
@2 protocol Identifiable{var id:Int{get}}
@3 struct User:Identifiable{id:Id,name:String,}
@4 enum Shape{case square(Int)case rectangle(Int,Int)case unknown}
@5 fn idOf<T:Identifiable>(value:T)->Int=value.id
@6 fn area(of shape:Shape)->Int{
@7 switch shape{
@8 case.square(side):
@9 return side*side
@10 case.rectangle(width,height):
@11 return width*height
@12 default:
@13 return 0}}
@14 fn swap(pair:(Int,String))->(String,Int){
@15 return(pair.1,pair.0)}
@16 fn main(){
@17 const user=User(id:7,name:"Ada")
@18 const(label,number)=swap((idOf(user),user.name))
@19 print("\(label) \(number)")
@20 const missing:Int?=nil
@21 if const value=missing{
@22 print(value)}else{
@23 print(missing??area(of:Shape.rectangle(2,3)))}}
```

### Ownership, borrowing, loops, arrays (`ownership.ashe`)

Current:

```ashe
struct Ledger {
    entries: Array<Int>,
    total: Int,
}

fn record(_ ledger: borrow mutable Ledger, amount value: copy Int) {
    ledger.total = ledger.total + value
}

fn close(ledger: own Ledger) -> Int {
    return ledger.total
}

fn sum(values: borrow Array<Int>) -> Int {
    var result = 0
    for value in values {
        result = result + value
    }
    return result
}

fn main() {
    var ledger = Ledger(entries: [], total: 0)
    var history: Array<Int> = []
    for amount in 1...3 {
        record(ledger, amount: amount)
        history.append(amount)
    }
    ledger.entries = history
    var round = 0
    while round < 10 {
        round = round + 1
        if round == 2 || round > 4 {
            continue
        }
        if round == 4 {
            break
        }
    }
    do {
        round = round - 1
    } while round > 0
    print(sum(ledger.entries))
    print(ledger.entries[0])
    print(close(ledger))
}
```

Minimal:

```text
struct Ledger{entries:Array<Int>,total:Int,}fn record(_ ledger:borrow mutable Ledger,amount value:copy Int){ledger.total=ledger.total+value}fn close(ledger:own Ledger)->Int{return ledger.total}fn sum(values:borrow Array<Int>)->Int{var result=0for value in values{result=result+value}return result}fn main(){var ledger=Ledger(entries:[],total:0)var history:Array<Int> =[]for amount in 1...3{record(ledger,amount:amount)history.append(amount)}ledger.entries=history var round=0while round<10{round=round+1if round==2||round>4{continue}if round==4{break}}do{round=round-1}while round>0print(sum(ledger.entries))print(ledger.entries[0])print(close(ledger))}
```

Renamed (G1 size estimate):

```text
struct Ledger{entries:Array<Int>,total:Int,}f record(_ ledger:borrow mutable Ledger,amount value:copy Int){ledger.total=ledger.total+value}f close(ledger:own Ledger)>Int{<ledger.total}f sum(values:borrow Array<Int>)>Int{var result=0 for value in values{result=result+value}<result}f main(){var ledger=Ledger(entries:[],total:0)var history:Array<Int>=[]for amount in 1...3{record(ledger,amount:amount)history.append(amount)}ledger.entries=history var round=0 while round<10{round=round+1?round==2||round>4{continue}?round==4{break}}d{round=round-1}while round>0 print(sum(ledger.entries))print(ledger.entries[0])print(close(ledger))}
```

Addressed (C2):

```text
@1 struct Ledger{entries:Array<Int>,total:Int,}
@2 fn record(_ ledger:borrow mutable Ledger,amount value:copy Int){
@3 ledger.total=ledger.total+value}
@4 fn close(ledger:own Ledger)->Int{
@5 return ledger.total}
@6 fn sum(values:borrow Array<Int>)->Int{
@7 var result=0
@8 for value in values{
@9 result=result+value}
@10 return result}
@11 fn main(){
@12 var ledger=Ledger(entries:[],total:0)
@13 var history:Array<Int> =[]
@14 for amount in 1...3{
@15 record(ledger,amount:amount)
@16 history.append(amount)}
@17 ledger.entries=history
@18 var round=0
@19 while round<10{
@20 round=round+1
@21 if round==2||round>4{
@22 continue}
@23 if round==4{
@24 break}}
@25 do{
@26 round=round-1}while round>0
@27 print(sum(ledger.entries))
@28 print(ledger.entries[0])
@29 print(close(ledger))}
```

### Errors, async, structured concurrency (`concurrency.ashe`)

Current:

```ashe
enum FetchError {
    case missing(Int)
}

fn validate(id: Int) throws FetchError -> Int {
    if id < 0 {
        throw FetchError.missing(id)
    }
    return id
}

async fn square(value: copy Int) -> Int {
    return value * value
}

fn main() {
    do {
        print(try validate(3))
    } catch error {
        print("error \(error)")
    }
    taskgroup {
        async const first = square(2)
        async const second = square(3)
        task {
            print(await square(4))
        }
        print(await first + await second)
    }
}
```

Minimal:

```text
enum FetchError{case missing(Int)}fn validate(id:Int)throws FetchError->Int{if id<0{throw FetchError.missing(id)}return id}async fn square(value:copy Int)->Int{return value*value}fn main(){do{print(try validate(3))}catch error{print("error \(error)")}taskgroup{async const first=square(2)async const second=square(3)task{print(await square(4))}print(await first+await second)}}
```

Renamed (G1 size estimate):

```text
E FetchError{missing(Int)}f validate(id:Int)!FetchError>Int{?id<0{^FetchError.missing(id)}<id}async f square(value:copy Int)>Int{<value*value}f main(){d{print($validate(3))}k error{print("error \(error)")}taskgroup{async c first=square(2)async c second=square(3)task{print(await square(4))}print(await first+await second)}}
```

Addressed (C2):

```text
@1 enum FetchError{case missing(Int)}
@2 fn validate(id:Int)throws FetchError->Int{
@3 if id<0{
@4 throw FetchError.missing(id)}
@5 return id}
@6 async fn square(value:copy Int)->Int{
@7 return value*value}
@8 fn main(){
@9 do{
@10 print(try validate(3))}catch error{
@11 print("error \(error)")}
@12 taskgroup{
@13 async const first=square(2)
@14 async const second=square(3)
@15 task{
@16 print(await square(4))}
@17 print(await first+await second)}}
```

### Foreign functions and unsafe (`interop.ashe`)

Current:

```ashe
foreign "C" from "m" {
    fn cbrt(value: Float64) -> Float64
}

foreign "C" from "c" {
    fn labs(value: Int) -> Int
}

fn main() {
    print(unsafe { labs(-42) })
    print(unsafe { cbrt(27.0) })
}
```

Minimal:

```text
foreign"C"from"m"{fn cbrt(value:Float64)->Float64}foreign"C"from"c"{fn labs(value:Int)->Int}fn main(){print(unsafe{labs(-42)})print(unsafe{cbrt(27.0)})}
```

Renamed (G1 size estimate):

```text
foreign"C"from"m"{f cbrt(value:Float64)>Float64}foreign"C"from"c"{f labs(value:Int)>Int}f main(){print(unsafe{labs(-42)})print(unsafe{cbrt(27.0)})}
```

Addressed (C2):

```text
@1 foreign"C"from"m"{
@2 fn cbrt(value:Float64)->Float64}
@3 foreign"C"from"c"{
@4 fn labs(value:Int)->Int}
@5 fn main(){
@6 print(unsafe{
@7 labs(-42)})
@8 print(unsafe{
@9 cbrt(27.0)})}
```

### Errors (the G1 program) (`errors_throws_do_catch.ashe`)

Current:

```ashe
enum ParseError {
    case empty
    case negative(Int)
}

fn parse(value: Int) throws ParseError -> Int {
    if value == 0 {
        throw ParseError.empty
    }
    if value < 0 {
        throw ParseError.negative(value)
    }
    return value * 2
}

fn main() {
    do {
        const doubled = try parse(4)
        print(doubled)
        print(try parse(-3))
    } catch error {
        print("error \(error)")
    }
}
```

Minimal:

```text
enum ParseError{case empty case negative(Int)}fn parse(value:Int)throws ParseError->Int{if value==0{throw ParseError.empty}if value<0{throw ParseError.negative(value)}return value*2}fn main(){do{const doubled=try parse(4)print(doubled)print(try parse(-3))}catch error{print("error \(error)")}}
```

Renamed (G1 size estimate):

```text
E ParseError{empty negative(Int)}f parse(value:Int)!ParseError>Int{?value==0{^ParseError.empty}?value<0{^ParseError.negative(value)}<value*2}f main(){d{c doubled=$parse(4)print(doubled)print($parse(-3))}k error{print("error \(error)")}}
```

Addressed (C2):

```text
@1 enum ParseError{case empty case negative(Int)}
@2 fn parse(value:Int)throws ParseError->Int{
@3 if value==0{
@4 throw ParseError.empty}
@5 if value<0{
@6 throw ParseError.negative(value)}
@7 return value*2}
@8 fn main(){
@9 do{
@10 const doubled=try parse(4)
@11 print(doubled)
@12 print(try parse(-3))}catch error{
@13 print("error \(error)")}}
```

### Modules and packages

`benchmarks/ai-native/corpus/project/modules_basic`: `import Geometry.Point`, `public` declarations in two modules. Its context responses are in section 3.

## 2. Hand-written forms of the G1 program

Nothing parses these; they illustrate size and shape.

The original G1 text (224 bytes; 76 tokens with each tokenizer):


```text
E ParseError{empty negative(Int)}f parse(value:Int)!ParseError>Int{?value==0{^ParseError.empty}?value<0{^ParseError.negative(value)}<value*2}f main(){d{c d=$parse(4)print(d)print($parse(-3))}k error{print("error \(error)")}}
```

S-expression AST (C5; 388 bytes; 108 tokens):

```text
(enum ParseError (case empty)(case negative Int))(fn parse ((_ value Int))(throws ParseError) Int (if (== value 0)(throw (. ParseError empty)))(if (< value 0)(throw (call (. ParseError negative) value)))(return (* value 2)))(fn main ()(do ((const doubled (try (call parse 4)))(call print doubled)(call print (try (call parse (neg 3)))))(catch error (call print (interp "error " error)))))
```

JSON AST, minified (C5; 854 bytes; 244, 269, 244 tokens):

```json
[{"enum":"ParseError","cases":[{"name":"empty"},{"name":"negative","types":["Int"]}]},{"fn":"parse","params":[{"label":"_","name":"value","type":"Int"}],"throws":"ParseError","returns":"Int","body":[{"if":{"op":"==","args":[{"var":"value"},0]},"then":[{"throw":{"member":[{"var":"ParseError"},"empty"]}}]},{"if":{"op":"<","args":[{"var":"value"},0]},"then":[{"throw":{"call":{"member":[{"var":"ParseError"},"negative"]},"args":[{"var":"value"}]}}]},{"return":{"op":"*","args":[{"var":"value"},2]}}]},{"fn":"main","params":[],"body":[{"do":[{"const":"doubled","value":{"try":{"call":{"var":"parse"},"args":[4]}}},{"call":{"var":"print"},"args":[{"var":"doubled"}]},{"call":{"var":"print"},"args":[{"try":{"call":{"var":"parse"},"args":[{"neg":3}]}}]}],"catch":"error","handler":[{"call":{"var":"print"},"args":[{"interp":["error ",{"var":"error"}]}]}]}]}]
```


### Sketches of C3 and C4

Not measured. Their syntax is illustrative.

C3, outline with relations:

```text
@1 enum ParseError {empty, negative(Int)}
@2 fn parse(value: Int) throws ParseError -> Int   calls: -   throws: @1
@3 fn main()                                       calls: @2  catches: @1
```

C4, edit operations on handles (applied to the original text, the rest untouched):

```text
file errors_throws_do_catch.ashe sha256:<digest>
replace @2.3 {
    return value * 3
}
```

## 3. A context response, complete

`ashe context --format json modules_basic --symbol ModulesBasic.main#function:main --budget 8000`. Printed: 818 / 817 / 891 tokens (`cl100k`/`o200k`/Qwen); minified: 562 / 563 / 635; compact text: 382 / 382 / 449.

As printed:

```json
{
  "budget": {
    "limit": 8000,
    "unit": "utf8CodeBytes",
    "used": 300
  },
  "command": "context",
  "files": [
    {
      "file": "Sources/Geometry/Point.ashe",
      "sha256": "d880240befd0eaa495b143c30edf47c9b97a93c87fa74080b9ce8b15109fb33e"
    },
    {
      "file": "Sources/Text/Label.ashe",
      "sha256": "00a8a0eff79866d59def95ebd428f51e30c7c7a2c20ade561bcbdaef55d65725"
    },
    {
      "file": "Sources/main.ashe",
      "sha256": "d53ee1b9b0837aace0417d045269ba66d1b6bb46d5ba77def6ddc8d2aedd9859"
    }
  ],
  "items": [
    {
      "file": "Sources/main.ashe",
      "form": "source",
      "id": "ModulesBasic.main#function:main",
      "origin": "source",
      "range": {
        "end": 195,
        "start": 41
      },
      "text": "fn main() {\n    const start = origin()\n    const target = Point(x: 3, y: 4)\n    print(describe(manhattan(target)))\n    print(describe(manhattan(start)))\n}",
      "tier": 0,
      "uses": [],
      "visibility": "private"
    },
    {
      "file": "Sources/Geometry/Point.ashe",
      "form": "source",
      "id": "ModulesBasic.Geometry.Point#struct:Point",
      "origin": "source",
      "range": {
        "end": 46,
        "start": 7
      },
      "text": "struct Point {\n    x: Int,\n    y: Int\n}",
      "tier": 1,
      "uses": [],
      "visibility": "public"
    },
    {
      "file": "Sources/Geometry/Point.ashe",
      "form": "signature",
      "id": "ModulesBasic.Geometry.Point#function:manhattan",
      "origin": "source",
      "range": {
        "end": 128,
        "start": 55
      },
      "text": "fn manhattan(_ point: borrow Point) -> Int",
      "tier": 2,
      "uses": [],
      "visibility": "public"
    },
    {
      "file": "Sources/Geometry/Point.ashe",
      "form": "signature",
      "id": "ModulesBasic.Geometry.Point#function:origin",
      "origin": "source",
      "range": {
        "end": 190,
        "start": 137
      },
      "text": "fn origin() -> Point",
      "tier": 2,
      "uses": [],
      "visibility": "public"
    },
    {
      "file": "Sources/Text/Label.ashe",
      "form": "signature",
      "id": "ModulesBasic.Text.Label#function:describe",
      "origin": "source",
      "range": {
        "end": 81,
        "start": 7
      },
      "text": "fn describe(_ distance: borrow Int) -> String",
      "tier": 2,
      "uses": [],
      "visibility": "public"
    }
  ],
  "omitted": [],
  "schemaVersion": 1,
  "success": true,
  "target": "ModulesBasic.main#function:main",
  "truncated": false
}
```

Compact text (R2), the same fields; numbers mean nothing outside the response:

```text
{"budget":{"limit":8000,"unit":"utf8CodeBytes","used":300},"command":"context","omitted":[],"schemaVersion":1,"success":true,"target":"ModulesBasic.main#function:main","truncated":false}
F0 Sources/Geometry/Point.ashe d880240befd0eaa495b143c30edf47c9b97a93c87fa74080b9ce8b15109fb33e
F1 Sources/Text/Label.ashe 00a8a0eff79866d59def95ebd428f51e30c7c7a2c20ade561bcbdaef55d65725
F2 Sources/main.ashe d53ee1b9b0837aace0417d045269ba66d1b6bb46d5ba77def6ddc8d2aedd9859
## ModulesBasic.main#function:main F2:41-195 source private source t0
fn main() {
    const start = origin()
    const target = Point(x: 3, y: 4)
    print(describe(manhattan(target)))
    print(describe(manhattan(start)))
}
## ModulesBasic.Geometry.Point#struct:Point F0:7-46 source public source t1
struct Point {
    x: Int,
    y: Int
}
## ModulesBasic.Geometry.Point#function:manhattan F0:55-128 signature public source t2
fn manhattan(_ point: borrow Point) -> Int
## ModulesBasic.Geometry.Point#function:origin F0:137-190 signature public source t2
fn origin() -> Point
## ModulesBasic.Text.Label#function:describe F1:7-81 signature public source t2
fn describe(_ distance: borrow Int) -> String
```

## 4. Raw results

Layout variants, 84 of 88 distinct `.ashe` files under `examples`, `benchmarks`, `crates`, `tests` (4 do not parse). Total tokens:

| Variant | Bytes | `cl100k` | `o200k` | Qwen |
|---|---|---|---|---|
| current | 46,228 | 13,736 | 14,246 | 16,857 |
| comments removed | 45,518 | 13,620 | 14,130 | 16,741 |
| no indentation | 39,830 | 12,472 | 12,982 | 15,593 |
| minimal | 36,368 | 11,361 | 11,827 | 14,482 |
| renamed (G1 estimate) | 34,214 | 11,255 | 11,710 | 14,376 |
| addressed (C2) | 42,733 | 14,132 | 14,581 | 18,420 |

Median saving per file of `minimal`: 24.4, 23.4, 24.0 %.

Context breakdown, `o200k`, medians per response:

| | modules_basic (4 requests) | generated 82 files (12) |
|---|---|---|
| printed / minified / compact text | 553.5 / 369.5 / 260 | 281 / 198 / 154 |
| indentation | 184 | 83 |
| digests | 73.5 | 40 |
| fixed metadata | 52 | 44 |
| identifiers | 36 | 24 |
| paths | 34 | 16 |
| ranges | 30 | 10 |
| source text | 37 | 23 |
| property names over one-letter | 5 | 4 |
| escaping | 4 | 1 |
| all requests; repeated items; repeated file entries | 1,604; 272; 306 | 2,801; 198; 156 |
| `references` printed / minified | 348 / 224.5 | 203 / 138 |
| `symbols` printed / minified | 730 / 434 | 148,965 / 94,176 |

Selection (`o200k`): all files / files `references` names / one `context` response: 4 files 143 / 90 / 554; 82 files 24,181 / 288 / 281; 2 files with 400 users 5,238 / 5,223 / 347.

## 5. Scripts

Throwaway measuring code, kept here so the numbers can be reproduced; it is not part of the build or CI. Set up: a virtual environment with `pip install --require-hashes -r benchmarks/requirements-tokenizers.txt`, the pinned `tokenizer.json` saved as `qwen-tokenizer.json` in a work directory `S`, and a release build of `ashe`.

`repr`, a Rust program with path dependencies on `ashe-ast`, `ashe-lexer`, `ashe-parser` and `serde_json`; it takes `.ashe` paths, asserts equivalence and writes `variants.json`:

```rust
//! For every file given: the source without comments, without indentation,
//! and as tokens with only the spaces needed. Each variant must give the same
//! tokens and, spans aside, the same AST.
use ashe_ast::NodeKind;
use ashe_lexer::{PieceKind, lex, lex_lossless};
use ashe_parser::{NodeIndex, parse};

fn tokens(source: &str) -> Option<Vec<(String, String)>> {
    Some(
        lex(source)
            .ok()?
            .iter()
            .map(|t| (format!("{:?}", t.kind), source[t.span.start..t.span.end].to_owned()))
            .filter(|(kind, _)| kind != "Eof")
            .collect(),
    )
}

fn shape(source: &str) -> Option<String> {
    let text = format!("{:?}", parse(source).ok()?);
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("Span {") {
        out.push_str(&rest[..at]);
        rest = &rest[at + rest[at..].find('}').unwrap() + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn main() {
    let mut rows = Vec::new();
    let mut skipped = 0;
    for path in std::env::args().skip(1) {
        let source = std::fs::read_to_string(&path).unwrap();
        let (Some(want), Some(ast)) = (tokens(&source), shape(&source)) else {
            skipped += 1;
            continue;
        };
        let view = lex_lossless(&source);
        let text = |p: &ashe_lexer::Piece| &source[p.span.start..p.span.end];
        let nocomment: String = view
            .pieces()
            .iter()
            .filter(|p| p.kind != PieceKind::Comment)
            .map(text)
            .collect();
        let nocomment: String = nocomment
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.is_empty())
            .map(|l| format!("{l}\n"))
            .collect();
        // Leading whitespace of each line, outside multi-line literals.
        let mut noindent = String::new();
        let mut at_start = true;
        for p in lex_lossless(&nocomment).pieces() {
            let s = &nocomment[p.span.start..p.span.end];
            if !(at_start && p.kind == PieceKind::Whitespace) {
                noindent.push_str(s);
            }
            at_start = p.kind == PieceKind::LineBreak;
        }
        let mut minimal = String::new();
        let mut previous = String::new();
        for (_, t) in &want {
            if !previous.is_empty() {
                let joined = format!("{previous}{t}");
                let apart = tokens(&joined).is_some_and(|got| {
                    got.len() == 2 && got[0].1 == previous && got[1].1 == *t
                });
                if !apart {
                    minimal.push(' ');
                }
            }
            minimal.push_str(t);
            previous = t.clone();
        }
        for (name, variant) in [("nocomment", &nocomment), ("noindent", &noindent), ("minimal", &minimal)] {
            assert_eq!(tokens(variant).as_ref(), Some(&want), "{name} tokens {path}");
            assert_eq!(shape(variant).as_ref(), Some(&ast), "{name} AST {path}");
        }
        // G1 size estimate: the abbreviations of the experimental syntax applied
        // to every token. Not a parseable grammar.
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let mut renamed = String::new();
        for (_, t) in &want {
            let t = match t.as_str() {
                "fn" => "f", "enum" => "E", "return" => "<", "throw" => "^", "try" => "$",
                "if" => "?", "const" => "c", "do" => "d", "catch" => "k", "throws" => "!",
                "->" => ">", "case" => "", other => other,
            };
            if renamed.chars().last().is_some_and(word) && t.chars().next().is_some_and(word) {
                renamed.push(' ');
            }
            renamed.push_str(t);
        }
        // G2: minimal layout, one line per declaration or statement, each with
        // a handle that means something only inside this view.
        let (_, index) = NodeIndex::parse(&source).unwrap();
        use NodeKind::*;
        let starts: std::collections::BTreeSet<usize> = index
            .nodes()
            .iter()
            .filter(|n| matches!(n.kind, Import | ForeignBlock | ForeignFunction | Function | TypeAlias
                | Protocol | Enum | Struct | Binding | Assignment | Return | Throw | If | IfLet | While
                | DoWhile | ForRange | ForCollection | Break | Continue | DoCatch | TaskGroup | Task
                | Switch | SwitchCase | ExpressionStatement))
            .map(|n| n.range.start)
            .collect();
        let mut addressed = String::new();
        let mut handle = 0;
        let mut previous = String::new();
        for t in lex(&source).unwrap() {
            let text = &source[t.span.start..t.span.end];
            if text.is_empty() {
                continue;
            }
            if starts.contains(&t.span.start) {
                handle += 1;
                addressed.push_str(&format!("\n@{handle} "));
            } else if !previous.is_empty() {
                let joined = format!("{previous}{text}");
                if !tokens(&joined).is_some_and(|g| g.len() == 2 && g[0].1 == previous && g[1].1 == text) {
                    addressed.push(' ');
                }
            }
            addressed.push_str(text);
            previous = text.to_owned();
        }
        rows.push(serde_json::json!({"renamed": renamed, "addressed": addressed.trim_start(), "path": path, "current": source, "nocomment": nocomment, "noindent": noindent, "minimal": minimal}));
    }
    eprintln!("parsed {} skipped {}", rows.len(), skipped);
    println!("{}", serde_json::Value::Array(rows));
}
```

`count.py`, the tokenizers (included by the others):

```python
import hashlib, json, sys, statistics
import tiktoken
from pathlib import Path
from tokenizers import Tokenizer
S = Path(sys.argv[1]); lock = json.loads(Path(sys.argv[2]).read_text())["huggingface"]
qwen = S / "qwen-tokenizer.json"
if not qwen.exists():
    import urllib.request
    url = f"https://huggingface.co/{lock['model']}/resolve/{lock['revision']}/{lock['tokenizer_path']}"
    urllib.request.urlretrieve(url, qwen)
assert hashlib.sha256(qwen.read_bytes()).hexdigest() == lock["tokenizer_sha256"]
q = Tokenizer.from_file(str(qwen))
COUNT = {n: (lambda s, e=tiktoken.get_encoding(n): len(e.encode_ordinary(s))) for n in ("cl100k_base", "o200k_base")}
COUNT["qwen2.5-coder"] = lambda s: len(q.encode(s, add_special_tokens=False).ids)
```

`v2.py`, variant totals (`python v2.py S tokenizer-lock.json`, with `files.txt` run through `repr` into `variants.json`, and the five programs into `examples.json`):

```python
exec(open(__import__("sys").argv[1]+"/count.py").read())
V=["current","nocomment","noindent","minimal","renamed","addressed"]
for label,f in (("corpus","variants.json"),("examples","examples.json")):
    rows=json.loads((S/f).read_text())
    print(label,"files",len(rows),"bytes",{v:sum(len(r[v].encode()) for r in rows) for v in V})
    for n,c in COUNT.items():
        base=sum(c(r["current"]) for r in rows)
        print(f"  {n:14}", " ".join(f"{v}={sum(c(r[v]) for r in rows)}({100*(sum(c(r[v]) for r in rows)/base-1):+.1f}%)" for v in V))
    if label=="examples":
        for r in rows:
            c=COUNT["cl100k_base"]; print("   ",r["path"].split("/")[-1], {v:c(r[v]) for v in V})
print("words (tokens in cl100k/o200k/qwen, alone and after a space):")
for w in ["fn","enum","return","throw","try","if","const","do","catch","throws","->","case","f","E","<","^","$","?","c","d","k","!",">","async","await","taskgroup","borrow","mutable","struct","protocol","typealias","switch","continue","otherwise","concurrent","foreign","unsafe","public","private","package","import","default","while","for","else","var","break"]:
    print(f"{w}:{[c(w) for c in COUNT.values()]}/{[c(' '+w) for c in COUNT.values()]}", end="  ")
```

`render.py`, the compact text rendering:

```python
import json
def render(d):
    """Every field of the response, once, as text: files get a short number."""
    n = {f["file"]: i for i, f in enumerate(d["files"])}
    head = {k: v for k, v in d.items() if k not in ("files", "items")}
    out = [json.dumps(head, separators=(",", ":"))]
    out += [f'F{n[f["file"]]} {f["file"]} {f["sha256"]}' for f in d["files"]]
    for i in d["items"]:
        rest = {k: v for k, v in i.items() if k not in ("file", "id", "text", "range", "form", "origin", "tier", "visibility") and v not in ([], None)}
        where = f'F{n[i["file"]]}:{i["range"]["start"]}-{i["range"]["end"]}' if "file" in i and i.get("range") else ""
        out.append(f'## {i["id"]} {where} {i["form"]} {i["visibility"]} {i["origin"]} t{i["tier"]}' + (" " + json.dumps(rest, separators=(",", ":")) if rest else ""))
        out.append(i["text"])
    return "\n".join(out) + "\n"
```

`ctx2.py`, the breakdown (`python ctx2.py S tokenizer-lock.json <repository>`):

```python
import json, subprocess, sys, shutil, tempfile, statistics, re
exec(open(sys.argv[1]+"/count.py").read())
R=Path(sys.argv[3]); B=R/"target/release/ashe"
sys.path.insert(0,str(R/"benchmarks/ai-native")); sys.path.insert(0,str(R/"benchmarks"))
import measure_check_latency as mcl
exec(open(S/"render.py").read())
def run(*a): return subprocess.run([str(B),*a],capture_output=True,text=True,check=True).stdout
work=Path(tempfile.mkdtemp())
basic=work/"basic"; shutil.copytree(mcl.MEDIUM,basic,ignore=shutil.ignore_patterns(".ashe"))
targets={"modules_basic":basic,"generated-80":mcl.write_files(work/"l",mcl.generated_large_project())}
mini=lambda d: json.dumps(d,separators=(",",":"),ensure_ascii=False)
def strip(d, keys):
    if isinstance(d,dict): return {k:strip(v,keys) for k,v in d.items() if k not in keys}
    if isinstance(d,list): return [strip(x,keys) for x in d]
    return d
def blank(d, keys):
    if isinstance(d,dict): return {k:("" if k in keys and isinstance(v,str) else blank(v,keys)) for k,v in d.items()}
    if isinstance(d,list): return [blank(x,keys) for x in d]
    return d
def keys_blank(d):
    # Same values under one-character property names.
    names={}
    def go(v):
        if isinstance(v,dict): return {names.setdefault(k,chr(97+len(names))):go(x) for k,x in v.items()}
        if isinstance(v,list): return [go(x) for x in v]
        return v
    return go(d)
c=COUNT["o200k_base"]
for name,root in targets.items():
    symbols=[s for s in json.loads(run("symbols","--format","json",str(root)))["symbols"] if s["kind"]=="function"]
    picked=symbols[::max(1,len(symbols)//12)][:12]
    raws=[run("context","--format","json",str(root),"--symbol",s["id"],"--budget","8000") for s in picked]
    docs=[json.loads(r) for r in raws]
    parts={}
    for raw,d in zip(raws,docs):
        m=c(mini(d))
        for k,v in {"total printed":c(raw),"indentation":c(raw)-m,"minified":m,
          "property names (vs one-letter names)":m-c(mini(keys_blank(d))),
          "identifiers (id, target, uses)":m-c(mini(blank(d,{"id","target"}))),
          "file paths":m-c(mini(blank(d,{"file"}))),
          "digests":m-c(mini(blank(d,{"sha256"}))),
          "ranges":m-c(mini(strip(d,{"range"}))),
          "fixed metadata":m-c(mini(strip(d,{"schemaVersion","success","command","budget","truncated","omitted","origin"}))),
          "source text":sum(c(i["text"]) for i in d["items"]),
          "escaping of source":sum(c(json.dumps(i["text"],ensure_ascii=False)[1:-1])-c(i["text"]) for i in d["items"]),
          "text rendering":c(render(d))}.items():
            parts.setdefault(k,[]).append(v)
    print(name,"n=",len(docs),{k:statistics.median(v) for k,v in parts.items()})
    # Repetition across requests of one session.
    seen_items=set(); seen_files=set(); items=rep_items=files=rep_files=0
    for d in docs:
        for i in d["items"]:
            key=(i["id"],i["form"]); items+=c(mini(i)); rep_items+=c(mini(i)) if key in seen_items else 0; seen_items.add(key)
        for f in d["files"]:
            files+=c(mini(f)); rep_files+=c(mini(f)) if f["file"] in seen_files else 0; seen_files.add(f["file"])
    total=sum(c(mini(d)) for d in docs)
    print(f"  across the {len(docs)} requests: {total} tokens, of which items already sent {rep_items}, file entries already sent {rep_files}")
    if name=="modules_basic":
        d=json.loads(run("context","--format","json",str(root),"--symbol","ModulesBasic.main#function:main","--budget","8000"))
        (S/"full.json").write_text(run("context","--format","json",str(root),"--symbol","ModulesBasic.main#function:main","--budget","8000"))
        (S/"full.txt").write_text(render(d))
        for n,f in COUNT.items(): print("  full example",n,"printed",f((S/"full.json").read_text()),"minified",f(mini(d)),"text",f(render(d)))
    r=[run("references","--format","json",str(root),"--symbol",s["id"]) for s in picked]
    s_=run("symbols","--format","json",str(root))
    print("  references printed/minified",statistics.median(map(c,r)),statistics.median(c(mini(json.loads(x))) for x in r),"symbols",c(s_),c(mini(json.loads(s_))))
shutil.rmtree(work)
```

`ctx.py`, selection against reading files:

```python
import json, subprocess, sys, tempfile, statistics, shutil
from pathlib import Path
exec(open(sys.argv[1]+"/count.py").read())
R = Path(sys.argv[3]); B = R/"target/release/ashe"
sys.path.insert(0, str(R/"benchmarks/ai-native")); sys.path.insert(0, str(R/"benchmarks"))
import measure_check_latency as mcl, ab_check_latency as ab
def run(*a): return subprocess.run([str(B), *a], capture_output=True, text=True, check=True).stdout
work = Path(tempfile.mkdtemp(prefix="repr-ctx-"))
basic = work/"basic"; shutil.copytree(mcl.MEDIUM, basic, ignore=shutil.ignore_patterns(".ashe"))
targets = {"modules_basic": basic, "generated-80": mcl.write_files(work/"large", mcl.generated_large_project()),
           "hub-400": mcl.write_files(work/"hub", ab.hub_project(400))}
count = COUNT["o200k_base"]
out = {}
for name, root in targets.items():
    symbols = [s for s in json.loads(run("symbols","--format","json",str(root)))["symbols"] if s["kind"]=="function"]
    picked = symbols[::max(1,len(symbols)//12)][:12]
    files = {p.relative_to(root).as_posix(): p.read_text() for p in root.rglob("*.ashe")}
    everything = sum(map(count, files.values()))
    rows = []
    for s in picked:
        raw = run("context","--format","json",str(root),"--symbol",s["id"],"--budget","8000")
        doc = json.loads(raw)
        refs = run("references","--format","json",str(root),"--symbol",s["id"])
        r = json.loads(refs)
        touched = set()
        def walk(v):
            if isinstance(v, dict):
                for k, x in v.items():
                    if k in ("file","path") and isinstance(x,str): touched.add(x)
                    walk(x)
            elif isinstance(v, list):
                for x in v: walk(x)
        walk(r)
        named = sum(count(t) for f,t in files.items() if any(f.endswith(x) or x.endswith(f) for x in touched))
        sources = []
        def texts(v):
            if isinstance(v, dict):
                for k,x in v.items():
                    if k in ("text","source","content","excerpt") and isinstance(x,str): sources.append(x)
                    else: texts(x)
            elif isinstance(v,list):
                for x in v: texts(x)
        texts(doc)
        minified = count(json.dumps(doc, separators=(",",":")))
        rows.append({"id": s["id"], "context": count(raw), "context_minified": minified, "source_in_context": sum(map(count,sources)),
                     "referencing_files": named, "references_json": count(refs), "keys": sorted(doc)})
    med = lambda k: statistics.median(r[k] for r in rows)
    out[name] = {"files": len(files), "all_files_tokens": everything, "queries": len(rows),
                 **{k: med(k) for k in ("context","context_minified","source_in_context","referencing_files","references_json")}}
    print(name, out[name]); 
    if name=="modules_basic": print(raw[:1800])
shutil.rmtree(work)
```

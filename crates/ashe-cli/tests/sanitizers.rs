mod common;
use common::*;

#[test]
fn executes_heap_and_c_runtime_paths_under_sanitizers() {
    let source = r#"struct Bag { name: String, values: Array<String> }
struct Label { text: String }
struct TextPair { first: String, second: String }
enum Packet { case values(String, Array<String>) }
enum LookupError { case missing(String) }
fn makeText(value: Int) -> String { return "item-\(value)" }
fn makeBag() -> Bag { return Bag(name: makeText(0), values: [makeText(1), makeText(2)]) }
fn makeTexts() -> Array<String> { return [makeText(9), makeText(10)] }
fn makeOptionalTexts() -> Array<String?> { return [makeText(80), nil] }
fn maybeTextArray(value: Bool) -> Array<String>? {
    if value { return makeTexts() }
    return nil
}

fn makeNestedTexts() -> Array<Array<String>> { return [[makeText(19)]] }
fn makeTextTuple() -> (String, (String, String)) {
    return (makeText(35), (makeText(36), makeText(37)))
}

fn firstDynamicText(values: Array<String>) -> String {
    for text in values { return text }
    return ""
}
fn firstDynamicChar(text: String) -> Char {
    for scalar in text { return scalar }
    return '!'
}
fn ignoreCheckedResult(result: Result<String, BoundsError>, later: String) {}
fn ignoreOptionalResult(result: Result<String?, BoundsError>) {}
fn ignoreNestedResult(result: Result<Array<String>, BoundsError>) {}
fn ignoreTextAndInt(text: String, later: Int) {}
fn checkedNestedAt(values: Array<Array<String>>, index: Int) -> Result<Array<String>, BoundsError> {
    return values.checkedAt(index)
}
fn showNestedResult(result: Result<Array<String>, BoundsError>) {
    switch result {
        case .success(value): print(value)
        case .failure(error): print(error)
    }
}
fn borrowedFallback<T>(value: T, optional: T?) -> T { return optional ?? value }
fn checkedTextAt(index: Int) -> Result<String, BoundsError> {
    return makeTexts().checkedAt(index)
}
fn makePacket() -> Packet { return Packet.values(makeText(31), [makeText(32)]) }
fn failPacket(value: Float64) throws ConversionError -> Int { return try Int(value) }
fn failLookup() throws LookupError { throw LookupError.missing(makeText(76)) }
fn failIndex() throws ConversionError -> Int { return try Int(1.5) }
fn readWithFailingIndex() throws ConversionError -> Array<String> {
    return try makeNestedTexts()[try failIndex()]
}
fn readCheckedWithFailingIndex() throws ConversionError -> Result<String, BoundsError> {
    return try makeTexts().checkedAt(try failIndex())
}
fn readNestedCheckedWithFailingIndex() throws ConversionError -> Result<Array<String>, BoundsError> {
    return try makeNestedTexts().checkedAt(try failIndex())
}
fn makeArrayWithCoalescedTemporary() throws ConversionError -> Array<Array<String>> {
    return [maybeTextArray(false) ?? makeTexts(), try makeThrowingTexts()]
}
fn failText(value: Float64) throws ConversionError -> String {
    const ignored = try Int(value)
    return "unreachable"
}
fn makeThrowingTexts() throws ConversionError -> Array<String> {
    return [makeText(14), try failText(1.5)]
}
fn firstText(values: Array<String>) -> String { return values[0] }
fn secondText(bag: Bag) -> String { return bag.values[1] }
fn bagName(value: Bag) -> String { return value.name }
fn ignorePair(pair: (String, Bag), later: String) {}
fn optionalText(value: Int) -> String? {
    if value == 0 { return nil }
    return makeText(value)
}
fn returnOptionalPayload(value: String?) -> String? {
    if const text = value { return text }
    return nil
}
fn returnOptionalArray(value: Array<String>?) -> Array<String>? {
    if const items = value { return items }
    return nil
}
fn combineText(text: String, value: Int) -> String { return text }
fn throwAfterOptionalBinding(value: String?) throws ConversionError -> String {
    if const text = value {
        const ignored = try failInt(1.5)
        return text
    }
    return ""
}
fn failInt(value: Float64) throws ConversionError -> Int { return try Int(value) }
fn maximum() -> Int { return 9223372036854775807 }
fn main() {
    const optionalPayload = returnOptionalPayload(makeText(60)) ?? makeText(61)
    const optionalArrayPayload = returnOptionalArray(makeTexts()) ?? makeTexts()
    makeBag().values[0]
    makeBag().values.count
    makeNestedTexts()[0].count
    do {
        const unreachableOptionalPayload = try throwAfterOptionalBinding(makeText(64))
    } catch error {
        const ignoredError = error
    }
    do {
        ignoreTextAndInt(makeTextTuple().1.0, try failInt(1.5))
    } catch error {
        const ignoredError = error
    }
    var bag = makeBag()
    var values = bag.values
    const snapshot = values
    values.append(makeText(3))
    do {
        values[1] = makeText(4)
    } catch error {
        print(error)
    }
    bag.values = values
    print(bag)
    print(snapshot)
    print(values)
    var stringValues = makeTexts()
    var stringCopy = stringValues
    do {
        stringValues[0] = makeText(20)
        stringValues[1] = makeText(21)
    } catch error {
        print(error)
    }
    print(stringValues)
    print(stringCopy)
    var sourceStrings = [makeText(25)]
    var appendedStrings: Array<String> = []
    do {
        appendedStrings.append(sourceStrings[0])
        sourceStrings[0] = makeText(26)
    } catch error {
        print(error)
    }
    print(appendedStrings)
    print(sourceStrings)
    var nestedAppend: Array<Array<String>> = []
    do {
        nestedAppend.append([makeText(43), try failText(1.5)])
    } catch error {
        print(error)
    }
    print(nestedAppend)
    var selfAliasingStrings = [makeText(27), makeText(28)]
    do {
        selfAliasingStrings[0] = selfAliasingStrings[1]
        selfAliasingStrings[0] = selfAliasingStrings[0]
    } catch error {
        print(error)
    }
    print(selfAliasingStrings)
    const pair = (makeText(5), [makeText(6), makeText(7)])
    print(pair)
    print(makeBag().name)
    print(makeTextTuple().1.0)
    print(makeNestedTexts()[0][0])
    const optional: String? = makeText(8)
    print(optional ?? "empty")
    print(optionalText(0) ?? makeText(22))
    print(optionalText(23) ?? makeText(24))
    print((maybeTextArray(true) ?? makeTexts()).count)
    print((maybeTextArray(false) ?? makeTexts()).count)
    print("items \(values.count): \(bag.name)")
    print(optionalText(0) otherwise makeText(11))
    print(optionalText(12) ?? "fallback")
    print(makeText(16) == makeText(16))
    print(optionalText(17) == optionalText(17))
    print(Label(text: makeText(18)) == Label(text: makeText(18)))
    switch makePacket() {
        case .values(packetText, packetValues):
            print(packetText)
            print(packetValues)

    }
    const borrowedPacket = makePacket()
    switch borrowedPacket {
        case .values(borrowedPacketText, borrowedPacketValues):
            print(borrowedPacketText)
            print(borrowedPacketValues)

    }
    print(borrowedPacket)
    do {
        switch borrowedPacket {
            case .values(errorBorrowedPacketText, errorBorrowedPacketValues):
                const ignoredError = try failPacket(1.5)
                print(errorBorrowedPacketText)
                print(errorBorrowedPacketValues)

        }
    } catch error {
        const ignoredError = error
    }
    print(borrowedPacket)
    const borrowedTextTuple = makeTextTuple()
    const (borrowedTupleHead, (borrowedTupleMiddle, borrowedTupleTail)) = borrowedTextTuple
    print(borrowedTupleHead)
    print(borrowedTupleMiddle)
    print(borrowedTupleTail)
    print(borrowedTextTuple)
    do {
        switch makePacket() {
            case .values(errorPacketText, errorPacketValues):
                const enumErrorIgnored = try failPacket(1.5)
                print(errorPacketText)
                print(errorPacketValues)

        }
    } catch error {
        print(error)
    }
    do {
        const ignoredStruct = TextPair(first: makeText(54), second: try failText(1.5))
        print(ignoredStruct)
    } catch error {
        print(error)
    }
    do {
        const ignoredCoalescedStruct = TextPair(first: optionalText(55) ?? makeText(56), second: try failText(1.5))
        print(ignoredCoalescedStruct)
    } catch error {
        print(error)
    }
    for text in makeTexts() { print(text) }
    for scalar in makeText(13) { print(scalar) }
    print(firstDynamicText([makeText(38)]))
    for text in [makeText(39)] {
        const breakOwner = makeText(40)
        print(text)
        break
    }
    for text in [makeText(41)] {
        const continueOwner = makeText(42)
        continue
    }
    do {
        for text in [makeText(43)] {
            const errorOwner = makeText(44)
            const ignored = try failText(1.5)
            print(text)
        }
    } catch error {
        print(error)
    }
    print(firstDynamicChar(makeText(45)))
    for scalar in makeText(46) {
        const breakOwner = makeText(47)
        break
    }
    for scalar in makeText(48) {
        const continueOwner = makeText(49)
        continue
    }
    for index in 0..<16 {
        makeText(index)
        makeTexts()
        makeTextTuple()
        makeBag()
        makePacket()
        optionalText(index)
    }
    for index in 0..<4 {
        switch makeTexts().checkedAt(index) {
            case .success(_):
            case .failure(_):
        }
    }
    ignoreCheckedResult(checkedTextAt(0), makeText(74))
    ignoreCheckedResult(checkedTextAt(2), makeText(75))
    const borrowedIterationSource = [makeText(71)]
    do {
        for text in borrowedIterationSource {
            const ignored = try failText(1.5)
            print(text)
        }
    } catch error {
        const ignoredError = error
    }
    print(borrowedIterationSource)
    do {
        for text in makeTexts() {
            const ignored = try failText(1.5)
            print(text)
        }
    } catch error {
        const ignoredError = error
    }
    for text in makeTexts() {
        do {
            const ignored = try failText(1.5)
        } catch error {
            const ignoredError = error
        }
        if text == "" { print(text) }
        break
    }
    do {
        for scalar in makeText(50) {
            const errorOwner = makeText(51)
            const ignored = try failText(1.5)
            print(scalar)
        }
    } catch error {
        print(error)
    }
    var loopMutation = [makeText(52)]
    for text in loopMutation {
        print(text)
        loopMutation.append(makeText(53))
    }
    print(loopMutation)
    do {
        print(firstText(makeTexts()))
        print(bagName(makeBag()))
        print(secondText(makeBag()))
    } catch error {
        print(error)
    }
    do {
        const result = try failInt(1.5)
        print(result)
    } catch error {
        print(error)
    }
    do {
        const discarded = try makeThrowingTexts()
        print(discarded)
    } catch error {
        print(error)
    }
    do {
        const equal = makeText(15) == (try failText(1.5))
        print(equal)
    } catch error {
        print(error)
    }
    do {
        const ignoredTuple = (makeText(57), makeBag(), try failText(1.5))
        print(ignoredTuple)
    } catch error {
        const ignoredError = error
    }
    do {
        const ignoredArray = try makeArrayWithCoalescedTemporary()
        print(ignoredArray)
    } catch error {
        const ignoredError = error
    }
    do {
        const ignoredSuccessfulCheckedTuple = (makeNestedTexts().checkedAt(0), try failText(1.5))
        print(ignoredSuccessfulCheckedTuple)
    } catch error {
        const ignoredError = error
    }
    do {
        const ignoredFailedCheckedTuple = (makeNestedTexts().checkedAt(1), try failText(1.5))
        print(ignoredFailedCheckedTuple)
    } catch error {
        const ignoredError = error
    }
    do {
        ignorePair((makeText(58), makeBag()), try failText(1.5))
    } catch error {
        const ignoredError = error
    }
    do {
        const unreachable = try readWithFailingIndex()
        print(unreachable)
    } catch error {
        print(error)
    }
    do {
        const unreachableChecked = try readCheckedWithFailingIndex()
        print(unreachableChecked)
    } catch error {
        print(error)
    }
    do {
        ignoreCheckedResult(makeTexts().checkedAt(0), try failText(1.5))
    } catch error {
        const ignoredError = error
    }
    do {
        ignoreCheckedResult(makeTexts().checkedAt(2), try failText(1.5))
    } catch error {
        const ignoredError = error
    }
    do {
        const unreachableMemberSubscript = try makeBag().values[try failIndex()]
        print(unreachableMemberSubscript)
    } catch error {
        const ignoredError = error
    }
    do {
        const unreachableCoalescedArgument = try combineText(optionalText(0) ?? makeText(70), failInt(1.5))
        print(unreachableCoalescedArgument)
    } catch error {
        const ignoredError = error
    }
    do {
        if const boundText = optionalText(21) {
            const ignored = try failText(1.5)
            print(boundText)
        }
    } catch error {
        print(error)
    }
    do {
        if const boundTexts = returnOptionalArray(makeTexts()) {
            const ignored = try failText(1.5)
            print(boundTexts)
        }
    } catch error {
        const ignoredError = error
    }
    do {
        const ignoredInterpolation = "prefix \(makeTexts()) \(try failText(1.5))"
        print(ignoredInterpolation)
    } catch error {
        const ignoredError = error
    }
    do {
        const ignoredPacket = Packet.values(makeText(72), [makeText(73), try failText(1.5)])
        print(ignoredPacket)
    } catch error {
        const ignoredError = error
    }
    do {
        try failLookup()
    } catch error {
        const ignoredError = error
    }
    var optionalTexts: Array<String?> = []
    optionalTexts.append(makeText(77))
    optionalTexts.append(nil)
    var originalOptionalTexts = optionalTexts
    optionalTexts[0] = makeText(78)
    ignoreOptionalResult(makeOptionalTexts().checkedAt(0))
    ignoreOptionalResult(makeOptionalTexts().checkedAt(1))
    ignoreOptionalResult(makeOptionalTexts().checkedAt(2))
    ignoreNestedResult(makeNestedTexts().checkedAt(0))
    ignoreNestedResult(makeNestedTexts().checkedAt(1))
    const retainedFallback = makeText(83)
    const nilFallbackResult = borrowedFallback(retainedFallback, nil)
    const presentFallbackResult = borrowedFallback(retainedFallback, makeText(84))
    print(retainedFallback)
    print(nilFallbackResult)
    print(presentFallbackResult)
    var checkedNestedSource = makeNestedTexts()
    const checkedNestedResult = checkedNestedAt(checkedNestedSource, 0)
    checkedNestedSource[0] = [makeText(85)]
    showNestedResult(checkedNestedResult)
    print(checkedNestedSource)
    do {
        const unreachableNestedChecked = try readNestedCheckedWithFailingIndex()
        print(unreachableNestedChecked)
    } catch error {
        print(error)
    }
}"#;
    let ast = ashe_parser::parse(source).expect("parse sanitizer program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check sanitizer program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower sanitizer program");
    let llvm_ir =
        ashe_codegen_llvm::emit_with_allocation_tracking(&program).expect("emit sanitizer program");
    assert_sanitized_execution(
        &llvm_ir,
        "Bag(name: item-0, values: [item-1, item-4, item-3])\n[item-1, item-2]\n[item-1, item-4, item-3]\n[item-20, item-21]\n[item-9, item-10]\n[item-25]\n[item-26]\nconversion error\n[]\n[item-28, item-28]\n(item-5, [item-6, item-7])\nitem-0\nitem-36\nitem-19\nitem-8\nitem-22\nitem-23\n2\n2\nitems 3: item-0\nitem-11\nitem-12\ntrue\ntrue\ntrue\nitem-31\n[item-32]\nitem-31\n[item-32]\nvalues(item-31, [item-32])\nvalues(item-31, [item-32])\nitem-35\nitem-36\nitem-37\n(item-35, (item-36, item-37))\nconversion error\nconversion error\nconversion error\nitem-9\nitem-10\ni\nt\ne\nm\n-\n1\n3\nitem-38\nitem-39\nconversion error\ni\n[item-71]\nconversion error\nitem-52\n[item-52, item-53]\nitem-9\nitem-0\nitem-2\nconversion error\nconversion error\nconversion error\nconversion error\nconversion error\nconversion error\nitem-83\nitem-83\nitem-84\n[item-19]\n[[item-85]]\nconversion error\n",
    );
}

#[test]
fn releases_owned_values_from_unsafe_expression_scopes() {
    let source = r#"
fn main() {
    const result = unsafe {
        const local = "inside-\(42)"
        print(local)
        "result-\(local)"
    }
    print(result)
}
"#;
    let ast = ashe_parser::parse(source).expect("parse unsafe block sanitizer program");
    let analysis = ashe_semantics::analyze(source, &ast).expect("check unsafe block program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower unsafe block program");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit unsafe block sanitizer program");
    assert_sanitized_execution(&llvm_ir, "inside-42\nresult-inside-42\n");
}

#[test]
fn executes_both_ffi_directions_under_asan_and_ubsan() {
    let imported_source = r#"
foreign "C" from "fixture" { fn c_add(lhs: Int, rhs: Int) -> Int }
fn main() { print(unsafe { c_add(20, 22) }) }
"#;
    let imported_ast = ashe_parser::parse(imported_source).expect("parse C import sanitizer case");
    let imported_analysis = ashe_semantics::analyze(imported_source, &imported_ast)
        .expect("check C import sanitizer case");
    let imported_program =
        ashe_ir::lower(&imported_ast, &imported_analysis).expect("lower C import sanitizer case");
    let imported_ir =
        ashe_codegen_llvm::emit(&imported_program).expect("emit C import sanitizer case");
    assert_ffi_sanitized_execution(
        &imported_ir,
        "#include <stdint.h>\nint64_t c_add(int64_t lhs, int64_t rhs) { return lhs + rhs; }\n",
        "42\n",
    );

    let exported_source = r#"
@export(abi: "C", name: "ashe_add")
fn add(lhs: Int, rhs: Int) -> Int { return lhs + rhs }
"#;
    let exported_ast =
        ashe_parser::parse(exported_source).expect("parse Ashe export sanitizer case");
    let exported_analysis = ashe_semantics::analyze_library(exported_source, &exported_ast)
        .expect("check Ashe export sanitizer case");
    let exported_program = ashe_ir::lower(&exported_ast, &exported_analysis)
        .expect("lower Ashe export sanitizer case");
    let exported_ir =
        ashe_codegen_llvm::emit(&exported_program).expect("emit Ashe export sanitizer case");
    assert_ffi_sanitized_execution(
        &exported_ir,
        "#include <stdint.h>\n#include <stdio.h>\nextern int64_t ashe_add(int64_t lhs, int64_t rhs);\nint main(void) { printf(\"%lld\\n\", (long long)ashe_add(20, 22)); return 0; }\n",
        "42\n",
    );
}

#[test]
fn exported_string_bridge_validates_utf8_and_releases_owned_values_under_sanitizers() {
    let source = r#"
@export(abi: "C", name: "ashe_identity")
fn identity(input: borrow String) -> String { return input }
"#;
    let ast = ashe_parser::parse(source).expect("parse String export sanitizer case");
    let analysis =
        ashe_semantics::analyze_library(source, &ast).expect("check String export sanitizer case");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower String export sanitizer case");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit String export sanitizer case");
    assert_ffi_sanitized_execution(
        &llvm_ir,
        r#"
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int32_t ashe_identity(const uint8_t *, uint64_t, uint8_t **, uint64_t *);
void ashe_identity_release(uint8_t *, uint64_t);
void ashe_test_assert_no_live_allocations(void);

static void expect_valid(const uint8_t *input, uint64_t length) {
    uint8_t *output = (uint8_t *)1;
    uint64_t output_length = 99;
    assert(ashe_identity(input, length, &output, &output_length) == 0);
    if (length == 0) {
        assert(output == NULL && output_length == 0);
        ashe_identity_release(NULL, 0);
    } else {
        assert(output != NULL && output_length == length);
        assert(memcmp(output, input, (size_t)length) == 0);
        ashe_identity_release(output, output_length);
    }
}

static void expect_invalid_utf8(const uint8_t *input, uint64_t length) {
    uint8_t *output = (uint8_t *)1;
    uint64_t output_length = 99;
    assert(ashe_identity(input, length, &output, &output_length) == 2);
    assert(output == NULL && output_length == 0);
}

int main(void) {
    const uint8_t valid[] = {0, 0x7F, 0xC2, 0x80, 0xDF, 0xBF,
        0xE0, 0xA0, 0x80, 0xED, 0x9F, 0xBF,
        0xEE, 0x80, 0x80, 0xF0, 0x90, 0x80, 0x80,
        0xF4, 0x8F, 0xBF, 0xBF};
    expect_valid(valid, sizeof(valid));
    expect_valid(NULL, 0);

    const uint8_t continuation[] = {0x80};
    const uint8_t overlong_two[] = {0xC0, 0x80};
    const uint8_t overlong_three[] = {0xE0, 0x80, 0x80};
    const uint8_t surrogate[] = {0xED, 0xA0, 0x80};
    const uint8_t overlong_four[] = {0xF0, 0x80, 0x80, 0x80};
    const uint8_t too_large[] = {0xF4, 0x90, 0x80, 0x80};
    const uint8_t truncated[] = {0xF0, 0x9F};
    const uint8_t invalid_lead[] = {0xF5, 0x80, 0x80, 0x80};
    expect_invalid_utf8(continuation, sizeof(continuation));
    expect_invalid_utf8(overlong_two, sizeof(overlong_two));
    expect_invalid_utf8(overlong_three, sizeof(overlong_three));
    expect_invalid_utf8(surrogate, sizeof(surrogate));
    expect_invalid_utf8(overlong_four, sizeof(overlong_four));
    expect_invalid_utf8(too_large, sizeof(too_large));
    expect_invalid_utf8(truncated, sizeof(truncated));
    expect_invalid_utf8(invalid_lead, sizeof(invalid_lead));

    uint8_t *output = (uint8_t *)1;
    uint64_t output_length = 99;
    const uint8_t one_byte[] = {'x'};
    assert(ashe_identity(NULL, 1, &output, &output_length) == 1);
    assert(output == NULL && output_length == 0);
    assert(ashe_identity(one_byte, UINT64_MAX, &output, &output_length) == 3);
    assert(output == NULL && output_length == 0);
    output_length = 99;
    assert(ashe_identity(one_byte, 1, NULL, &output_length) == 1);
    assert(output_length == 0);
    output = (uint8_t *)1;
    assert(ashe_identity(one_byte, 1, &output, NULL) == 1);
    assert(output == NULL);

    ashe_test_assert_no_live_allocations();
    puts("SANITIZER_OK");
    return 0;
}
"#,
        "SANITIZER_OK\n",
    );
}

#[test]
fn executes_narrow_integer_families_and_results_under_sanitizers() {
    let source = r#"struct Sample { small: UInt8, wide: Int64, narrow: Int16 }
fn addInt16(a: Int16, b: Int16) -> Result<Int16, ArithmeticError> { return a.checkedAdd(b) }
fn widestUnsigned(a: UInt64, b: UInt64) -> UInt64 { return a.saturatingAdd(b) }
fn pick(values: Array<UInt32>, index: Int) -> UInt32 { return values[index] }
fn main() {
    const sample = Sample(small: 250, wide: -9223372036854775807, narrow: -32768)
    print(sample.small.saturatingAdd(10))
    print(sample.small.wrappingAdd(10))
    print(sample.wide.checkedSubtract(2))
    print(sample.narrow.saturatingSubtract(1))
    print(addInt16(32000, 767))
    print(addInt16(32000, 769))
    print(widestUnsigned(18446744073709551615, 1))
    const words: Array<UInt32> = [4294967295, 7]
    print(pick(words, 0).checkedDivide(0))
    print(words[1].saturatingMultiply(4294967295))
    const optional: UInt8? = 200
    print(optional ?? 0)
}"#;
    let ast = ashe_parser::parse(source).expect("parse narrow integer sanitizer program");
    let analysis =
        ashe_semantics::analyze(source, &ast).expect("check narrow integer sanitizer program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower narrow integer sanitizer program");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit narrow integer sanitizer program");
    assert_sanitized_execution(
        &llvm_ir,
        "255\n4\nfailure(overflow)\n-32768\nsuccess(32767)\nfailure(overflow)\n18446744073709551615\nfailure(divisionByZero)\n4294967295\n200\n",
    );
}

#[test]
fn executes_ordinary_integer_conversions_under_sanitizers() {
    let source = r#"fn widen(value: UInt8) -> Int16 { return Int16(value) }
fn main() {
    const values: Array<Int8> = [127, 0]
    print(UInt8(values[0]))
    print(widen(255))
    print(Int64(UInt32(4294967295)))
}"#;
    let ast = ashe_parser::parse(source).expect("parse conversion sanitizer program");
    let analysis =
        ashe_semantics::analyze(source, &ast).expect("check conversion sanitizer program");
    let program = ashe_ir::lower(&ast, &analysis).expect("lower conversion sanitizer program");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("emit conversion sanitizer program");
    assert_sanitized_execution(&llvm_ir, "127\n255\n4294967295\n");
}

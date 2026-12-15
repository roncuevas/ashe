enum CalculationError: Error {
    case overflow
}

func sum(_ limit: Int) throws -> Int {
    var index = 0
    var total = 0
    while index < limit {
        let (nextTotal, totalOverflow) = total.addingReportingOverflow(index)
        if totalOverflow {
            throw CalculationError.overflow
        }
        total = nextTotal
        let (nextIndex, indexOverflow) = index.addingReportingOverflow(1)
        if indexOverflow {
            throw CalculationError.overflow
        }
        index = nextIndex
    }
    return total
}

do {
    print(try sum(100_000_000))
} catch {
    print("overflow")
}

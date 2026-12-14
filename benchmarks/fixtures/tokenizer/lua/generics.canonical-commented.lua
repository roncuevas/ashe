-- Reuse a generic identity function with integer and string arrays.
local function identity(value)
    return value
end

local numbers = identity({7, 12, 19})
local words = identity({"ashe", "swift"})
print(string.format("first=%d,%s,count=%d,%d", numbers[1], words[1], #numbers, #words))

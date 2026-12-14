local function format(values)
    local items = {}
    for index, value in ipairs(values) do
        items[index] = tostring(value)
    end
    return "[" .. table.concat(items, ", ") .. "]"
end

local original = {1, 2, 3}
local changed = {}
for index, value in ipairs(original) do
    changed[index] = value
end
changed[#changed + 1] = 9
print("original=" .. format(original) .. ",changed=" .. format(changed))

-- Read an identifier through the interface accessor.
local HasIdentifier = {}

local User = {}
function User.new(id)
    return { id = id }
end

local function identifier(value)
    return HasIdentifier.getId(value)
end
function HasIdentifier.getId(value)
    return value.id
end

local user = User.new(42)
print("id=" .. identifier(user))

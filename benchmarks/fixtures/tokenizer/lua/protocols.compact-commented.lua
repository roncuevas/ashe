-- Read an identifier through the interface accessor.
local HasIdentifier={}
local User={}
function User.new(id)return{id=id}end
function HasIdentifier.getId(value)return value.id end
local function identifier(value)return HasIdentifier.getId(value)end
print("id="..identifier(User.new(42)))

# Read a required identifier through a constrained generic function.
abstract type HasIdentifier end

struct User <: HasIdentifier
    id::Int
end

identifier(value::T) where {T <: HasIdentifier} = value.id

println("id=$(identifier(User(42)))")

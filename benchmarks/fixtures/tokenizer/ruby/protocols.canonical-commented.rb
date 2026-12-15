# Read an identifier from an object that includes the marker module.
module HasIdentifier
end

class User
    include HasIdentifier

    attr_reader :id

    def initialize(id)
        @id = id
    end
end

def identifier(value)
    value.id
end

puts "id=#{identifier(User.new(42))}"

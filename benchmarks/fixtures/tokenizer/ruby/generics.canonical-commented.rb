# Reuse a generic identity function with integer and string arrays.
def identity(value)
  value
end

numbers = identity([7, 12, 19])
words = identity(["ashe", "swift"])
puts "first=#{numbers[0]},#{words[0]},count=#{numbers.length},#{words.length}"

struct U { var id: Int; var name: String }
var us = [U(id: 0, name: "a")]
for i in 0..<1000000 { us.append(U(id: i, name: "user \(i)")) }
var c = 0
for u in us { if u.name == "user 777" { c += u.id } }
print(c)

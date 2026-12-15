# Read a required identifier through a structural generic protocol.
from typing import Protocol, TypeVar

class HasIdentifier(Protocol):
    id: int

T = TypeVar("T", bound=HasIdentifier)

class User:
    def __init__(self, id: int) -> None:
        self.id = id

def identifier(value: T) -> int:
    return value.id

user = User(42)
print(f"id={identifier(user)}")

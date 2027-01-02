"""The instructions each form of AI-5.2c needs. Their tokens are counted; no
model has been given them.

They are complete against the rules of the codec, unlike the G1-complete text of
`../simulation/prompts.py`, which is kept as it was so its figures reproduce.
What every form needs equally (how to write Ashe itself) is left out."""

HUMAN = ""
MINIMAL = "Write Ashe with no indentation and only the spaces needed to separate words.\n"

_WORDS = """Ashe compact form. Write Ashe tokens unchanged except:
fn->f  enum->E  throws->!  ->->>  if->?  throw->^  return-><
do->d  const->c  try->$  catch->k
No spaces except between two words. No line breaks, except to end a // comment.
In an enum body omit `case`, unless a comment stands between `case` and its name.
A name E, f, c, d or k that would read as its keyword where it stands takes ` before it,
such as `c or `d at the start of a statement.
Text inside strings, including \\( ), stays ordinary Ashe.
"""

# G1-complete ends a statement only where the next one could be read into it.
_BOUNDARIES = """Write `;` before a statement starting with ? ^ or <, unless it follows { , the } of a
block (not of unsafe) or a case label.
Write `;` after a `<` that returns nothing, unless the block or case ends there.
"""

_ENDS = """End with `;` every statement that does not end with the } of its block: bindings,
assignments, return, throw, break, continue, calls and other expressions, unsafe { } used
as a statement, and do ... while. Declarations, members and blocks take none.
"""

_CLOSERS = """After the } that closes the body of a top-level function, struct, enum or protocol,
write its name: f a(){}a . A function written `= expression` and a foreign block take none.
"""

FORMS = {
    "human": HUMAN,
    "minimal": MINIMAL,
    "g1-complete": _WORDS + _BOUNDARIES,
    "g1c+ends": _WORDS + _ENDS,
    "g1c+closers": _WORDS + _BOUNDARIES + _CLOSERS,
    "g1.1-e": _WORDS + _ENDS + _CLOSERS,
}

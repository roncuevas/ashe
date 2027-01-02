"""The instructions each form and protocol would need. They are counted, not tested.

What every arm needs equally (how to write Ashe itself) is left out."""

G1_WORDS = """Ashe compact form. Write Ashe tokens unchanged except:
fn->f  enum->E (no `case` inside enum)  throws->!  ->->>  if->?  throw->^  return-><
do->d  const->c  try->$  catch->k
No spaces except between two words. No line breaks needed.
"""

G1C = G1_WORDS + """Write `;` before a statement starting with ? ^ or <, unless it follows { , a block } or a case label.
Write `;` after a `<` that returns nothing, unless the block or case ends there.
A variable named c or d that starts a statement is written `c or `d.
Text inside strings, including \\( ), stays ordinary Ashe.
"""

ALIAS = """A top-level declaration may start with #[a=Name b=Other]. Inside it, each identifier written
as an alias stands for that name. An alias is one letter that no identifier there uses (not c d E f k).
Aliases are not expanded inside strings. Diagnostics show the real names.
"""

FORMS = {
    "human": "",
    "minimal": "Write Ashe with no indentation and only the spaces needed to separate words.\n",
    "g1": G1_WORDS,
    "g1-complete": G1C,
    "g1.1-a": "Write Ashe with no indentation and only the spaces needed to separate words. "
              "In an enum body omit `case`. In a function declaration omit an empty `()`.\n",
    "g1c+alias-bound": G1C + ALIAS,
    "g1c+alias-rule": G1C + ALIAS,
}

PROTOCOLS = {
    "full": "Answer with the complete new content of the file and nothing else.\n",
    "search-replace": """Answer with one or more blocks:
path
<<<<<<< SEARCH
exact text now in the file, long enough to appear once
=======
new text
>>>>>>> REPLACE
""",
    "unified-diff": """Answer with a unified diff of the file, with 3 lines of context:
--- a/path
+++ b/path
@@ -start,count +start,count @@
then lines starting with space, - or +.
""",
    "handles": """The view shows an id #n before each declaration, member and statement. Answer with JSON:
{"version":1,"file":"<path>","digest":"<digest of the view>","operations":[...]}
Operations: {"op":"replace","node":{"id":n,"kind":"<kind>"},"code":"..."},
{"op":"insert","anchor":{"id":n,"kind":"<kind>"},"position":"before|after","code":"..."},
{"op":"delete","node":{"id":n,"kind":"<kind>"}}.
Ids refer to the view you read and are stale after any change. `code` is Ashe.
To remove a comment, list its id in "removeComments".
""",
}

TASKS = {
    "generate": "Write the program described by the specification.",
    "query": "State the type and declaration that the question names.",
    "modify": "In the function that totals one record, multiply by the index instead of adding it.",
    "insert": "Add a function after the totalling function that returns the larger of two values.",
    "delete": "Remove the unused helper function.",
    "multi": "Apply the same change in each of the named functions.",
    "rename": "Rename the shared bounding function and every call of it.",
    "fix": "Fix the reported diagnostic.",
    "ownership": "State which values the concurrent function owns, moves and awaits.",
}

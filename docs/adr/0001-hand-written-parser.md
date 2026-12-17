# 1. Write the lexer and parser by hand

**Context.** Groovy's grammar depends on context: string interpolation
switches lexer modes, `/` starts a regular expression or divides, and line
breaks only sometimes end a statement. The official ANTLR grammar handles this
with embedded Java code.

**Decision.** A hand-written lexer and a recursive descent parser, with
operator precedence handled by precedence climbing. The grammar chapter of the
Groovy 6 documentation and the `.g4` files are the reference.

**Consequences.** Full control over error messages and no generated code. We
must track grammar changes ourselves and rely on tests to find differences.

**Rejected.** `antlr4rust`, because the embedded Java code would need porting
anyway. Parser generators, because they cannot express the context rules.

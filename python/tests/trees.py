"""Turns a parsed statement into plain data, so two trees can be compared.

Everything an object from sqlparse.sql holds is in the result: its class,
every slot, the order of its children, and which object its parent link
points at.
"""


def describe(statement):
    """One tuple per node, depth first, parents before children."""
    order = []
    todo = [statement]
    while todo:
        node = todo.pop()
        order.append(node)
        if node.is_group:
            todo.extend(reversed(node.tokens))
    index = {id(node): n for n, node in enumerate(order)}
    rows = []
    for node in order:
        parent = node.parent
        rows.append((
            type(node),
            # A tuple of (path) alone would hide a token type that is equal
            # to the right one but is not the same object. match() uses `is`.
            id(node.ttype), repr(node.ttype),
            type(node.value), node.value,
            type(node.normalized), node.normalized,
            node.is_group, node.is_keyword, node.is_whitespace, node.is_newline,
            None if parent is None else index.get(id(parent), 'outside the tree'),
            [index[id(child)] for child in node.tokens] if node.is_group else None,
        ))
    return rows


def describe_all(statements):
    return [describe(statement) for statement in statements]

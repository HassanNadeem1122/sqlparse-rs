//! Builds python-sqlparse's own objects from a parsed statement.
//!
//! Code that walks a tree does it with `isinstance(x, sql.Parenthesis)`
//! and `x.ttype is tokens.Name`, so nothing but the real classes and the
//! real token types will do. They come from the installed `sqlparse`.

use pyo3::exceptions::PyImportError;
use pyo3::intern;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyList, PyString};

use sqlparse_rs::{Kind, Node, Statement, TokenType, PYTHON_VERSION};

/// Every class a node can have. [`Classes::kinds`] is indexed by `Kind`.
const KINDS: [Kind; 22] = [
    Kind::Token,
    Kind::TokenList,
    Kind::Statement,
    Kind::Identifier,
    Kind::IdentifierList,
    Kind::TypedLiteral,
    Kind::Parenthesis,
    Kind::SquareBrackets,
    Kind::Assignment,
    Kind::If,
    Kind::For,
    Kind::Comparison,
    Kind::Comment,
    Kind::Where,
    Kind::Over,
    Kind::Having,
    Kind::Case,
    Kind::Function,
    Kind::Begin,
    Kind::Operation,
    Kind::Values,
    Kind::Command,
];

// The lookups below index by `kind as usize` and `ttype as usize`.
const _: () = {
    let mut n = 0;
    while n < KINDS.len() {
        assert!(KINDS[n] as usize == n);
        n += 1;
    }
    let mut n = 0;
    while n < TokenType::ALL.len() {
        assert!(TokenType::ALL[n] as usize == n);
        n += 1;
    }
};

/// What `build` needs from the installed `sqlparse`, looked up once.
pub(crate) struct Classes {
    /// `object.__new__`: makes an object without running `__init__`, which
    /// would work out again what the Rust tree already holds.
    new: Py<PyAny>,
    kinds: Vec<Py<PyAny>>,
    ttypes: Vec<Py<PyAny>>,
}

impl Classes {
    /// The classes of the installed `sqlparse`. Raises ImportError if it is
    /// missing or is not the version this package reproduces.
    pub(crate) fn get(py: Python<'_>) -> PyResult<&Classes> {
        static CLASSES: PyOnceLock<Classes> = PyOnceLock::new();
        CLASSES.get_or_try_init(py, || Classes::load(py))
    }

    fn load(py: Python<'_>) -> PyResult<Classes> {
        let version = py.import("sqlparse")?.getattr("__version__")?;
        if !version.eq(PYTHON_VERSION)? {
            return Err(PyImportError::new_err(format!(
                "sqlparse_rust needs sqlparse {PYTHON_VERSION}, but {version} is installed"
            )));
        }
        let sql = py.import("sqlparse.sql")?;
        let token = py.import("sqlparse.tokens")?.getattr("Token")?;
        let mut kinds = Vec::with_capacity(KINDS.len());
        for kind in KINDS {
            kinds.push(sql.getattr(kind.name())?.unbind());
        }
        let mut ttypes = Vec::with_capacity(TokenType::ALL.len());
        for ttype in TokenType::ALL {
            // "Token.Keyword.DML" is tokens.Token.Keyword.DML.
            let mut found = token.clone();
            for name in ttype.path().split('.').skip(1) {
                found = found.getattr(name)?;
            }
            ttypes.push(found.unbind());
        }
        let new = py.import("builtins")?.getattr("object")?.getattr("__new__")?.unbind();
        Ok(Classes { new, kinds, ttypes })
    }

    /// One object with every slot set but the links to other objects.
    fn object<'py>(&self, py: Python<'py>, node: Node<'_>) -> PyResult<Bound<'py, PyAny>> {
        let object = self.new.bind(py).call1((self.kinds[node.kind() as usize].bind(py),))?;
        let value = PyString::new(py, node.value());
        object.setattr(intern!(py, "value"), &value)?;
        if node.normalized() == node.value() {
            object.setattr(intern!(py, "normalized"), value)?;
        } else {
            object.setattr(intern!(py, "normalized"), node.normalized())?;
        }
        object.setattr(intern!(py, "ttype"), node.ttype().map(|t| self.ttypes[t as usize].bind(py)))?;
        object.setattr(intern!(py, "is_group"), node.is_group())?;
        object.setattr(intern!(py, "is_keyword"), node.is_keyword())?;
        object.setattr(intern!(py, "is_whitespace"), node.is_whitespace())?;
        object.setattr(intern!(py, "is_newline"), node.is_newline())?;
        Ok(object)
    }

    /// The statement as a `sqlparse.sql.Statement`.
    pub(crate) fn build<'py>(&self, py: Python<'py>, statement: &Statement) -> PyResult<Bound<'py, PyAny>> {
        let tree = statement.tree();
        let mut objects: Vec<Option<Bound<'py, PyAny>>> = vec![None; tree.node_count()];
        let mut made = Vec::with_capacity(tree.node_count());
        let mut todo = vec![statement.root_id()];
        while let Some(id) = todo.pop() {
            if objects[id.index()].is_some() {
                continue;
            }
            objects[id.index()] = Some(self.object(py, tree.node(id))?);
            made.push(id);
            todo.extend(tree.children(id));
            // Usually made already. A parent that is not in the tree is
            // still an object that `token.parent` has to return.
            todo.extend(tree.parent(id));
        }
        for &id in &made {
            let object = objects[id.index()].as_ref().expect("every id in `made` has an object");
            object.setattr(intern!(py, "parent"), tree.parent(id).and_then(|p| objects[p.index()].as_ref()))?;
            if tree.node(id).is_group() {
                let children = tree.children(id).iter().map(|child| objects[child.index()].as_ref());
                object.setattr(intern!(py, "tokens"), PyList::new(py, children)?)?;
            }
        }
        Ok(objects[statement.root_id().index()].take().expect("the root is made first"))
    }
}

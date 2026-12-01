use std::{cell::RefCell, rc::Rc};

use mlua::{Function, Lua, Table};

const GROUP_SEPARATOR: &str = " > ";

pub struct TestCase {
    pub name: String,
    pub function: Option<Function>,
    pub hooks: Vec<Function>,
}

#[derive(Default)]
pub struct Registry {
    pub tests: Vec<TestCase>,
    pub setup: Option<Function>,
    groups: Vec<String>,
    hooks: Vec<Vec<Function>>,
    closed: bool,
}

impl Registry {
    pub fn close(&mut self) {
        self.closed = true;
    }

    fn check_open(&self, function: &str) -> mlua::Result<()> {
        if self.closed {
            Err(mlua::Error::runtime(format!(
                "{function}() can only be called while the test file loads, not inside a test"
            )))
        } else {
            Ok(())
        }
    }

    fn full_name(&self, name: &str) -> String {
        let mut parts = self.groups.clone();
        parts.push(name.to_string());
        parts.join(GROUP_SEPARATOR)
    }

    fn active_hooks(&self) -> Vec<Function> {
        self.hooks.iter().flatten().cloned().collect()
    }

    fn add(&mut self, name: &str, function: Option<Function>) -> mlua::Result<()> {
        self.check_open("test")?;
        let full = self.full_name(name);
        if self.tests.iter().any(|test| test.name == full) {
            return Err(mlua::Error::runtime(format!(
                "there are two tests named {full:?}"
            )));
        }
        let hooks = self.active_hooks();
        self.tests.push(TestCase {
            name: full,
            function,
            hooks,
        });
        Ok(())
    }
}

pub fn install(lua: &Lua, globals: &Table) -> mlua::Result<Rc<RefCell<Registry>>> {
    let registry = Rc::new(RefCell::new(Registry {
        hooks: vec![Vec::new()],
        ..Registry::default()
    }));

    let shared = registry.clone();
    globals.set(
        "test",
        lua.create_function(move |_, (name, function): (String, Function)| {
            shared.borrow_mut().add(&name, Some(function))
        })?,
    )?;
    let shared = registry.clone();
    globals.set(
        "skip",
        lua.create_function(move |_, (name, _function): (String, Option<Function>)| {
            shared.borrow_mut().add(&name, None)
        })?,
    )?;
    let shared = registry.clone();
    globals.set(
        "describe",
        lua.create_function(move |_, (name, body): (String, Function)| {
            {
                let mut registry = shared.borrow_mut();
                registry.check_open("describe")?;
                registry.groups.push(name);
                registry.hooks.push(Vec::new());
            }
            let result = body.call::<()>(());
            let mut registry = shared.borrow_mut();
            registry.groups.pop();
            registry.hooks.pop();
            result
        })?,
    )?;
    let shared = registry.clone();
    globals.set(
        "before_each",
        lua.create_function(move |_, hook: Function| {
            let mut registry = shared.borrow_mut();
            registry.check_open("before_each")?;
            registry
                .hooks
                .last_mut()
                .expect("the top level hook list always exists")
                .push(hook);
            Ok(())
        })?,
    )?;
    let shared = registry.clone();
    globals.set(
        "setup",
        lua.create_function(move |_, hook: Function| {
            let mut registry = shared.borrow_mut();
            registry.check_open("setup")?;
            if !registry.groups.is_empty() {
                return Err(mlua::Error::runtime(
                    "setup() belongs at the top of the file, outside describe()",
                ));
            }
            if registry.setup.is_some() {
                return Err(mlua::Error::runtime(
                    "setup() can only be called once per file",
                ));
            }
            registry.setup = Some(hook);
            Ok(())
        })?,
    )?;
    Ok(registry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_name_tests_and_scope_hooks() {
        let lua = Lua::new();
        let registry = install(&lua, &lua.globals()).unwrap();
        lua.load(
            "before_each(function() end)
             describe('home', function()
                 before_each(function() end)
                 test('adds', function() end)
                 skip('later')
             end)
             test('top', function() end)",
        )
        .exec()
        .unwrap();
        let registry = registry.borrow();
        let names: Vec<&str> = registry
            .tests
            .iter()
            .map(|test| test.name.as_str())
            .collect();
        assert_eq!(names, ["home > adds", "home > later", "top"]);
        assert_eq!(registry.tests[0].hooks.len(), 2);
        assert_eq!(registry.tests[2].hooks.len(), 1);
        assert!(registry.tests[1].function.is_none());
    }

    #[test]
    fn misuse_is_reported() {
        let lua = Lua::new();
        let registry = install(&lua, &lua.globals()).unwrap();
        let duplicate = lua
            .load("test('a', function() end) test('a', function() end)")
            .exec()
            .unwrap_err();
        assert!(duplicate.to_string().contains("two tests named"));
        let nested = lua
            .load("describe('g', function() setup(function() end) end)")
            .exec()
            .unwrap_err();
        assert!(nested.to_string().contains("outside describe"));
        registry.borrow_mut().close();
        assert!(lua.load("test('b', function() end)").exec().is_err());
    }
}

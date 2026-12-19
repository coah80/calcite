use super::{arg, service_loader};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

const MANAGER: &str = "javax/script/ScriptEngineManager";
const ABSTRACT: &str = "javax/script/AbstractScriptEngine";
const ENGINE: &str = "javax/script/ScriptEngine";
const FACTORY: &str = "javax/script/ScriptEngineFactory";
const CONTEXT: &str = "javax/script/ScriptContext";
const SIMPLE: &str = "javax/script/SimpleScriptContext";
const BINDINGS: &str = "javax/script/Bindings";
const MAP: &str = "javax/script/SimpleBindings";

pub(super) fn native(class: &str) -> bool {
    matches!(
        class,
        MANAGER | ABSTRACT | ENGINE | FACTORY | CONTEXT | SIMPLE | BINDINGS | MAP
    )
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    matches!(
        (name, target),
        (ABSTRACT, ENGINE)
            | (SIMPLE, CONTEXT)
            | (MAP, BINDINGS | "java/util/Map")
            | (BINDINGS, "java/util/Map")
    )
}

impl Execution<'_> {
    fn script_bindings(&mut self) -> Result<Value> {
        self.allocate(MAP, Data::Map(Vec::new()))
    }

    fn script_context(&mut self, bindings: Value) -> Result<Value> {
        let context = self.new_object(SIMPLE)?;
        self.put(context, "engine", bindings)?;
        Ok(context)
    }

    pub(super) fn script_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        let scope = |v| match v {
            Int(100) => Ok("engine"),
            Int(200) => Ok("global"),
            _ => Err(Fault::new(
                "java/lang/IllegalArgumentException",
                "invalid script scope",
            )),
        };
        let value = match (m.class, m.name) {
            (MANAGER, "<init>") => {
                let factory = self.vm.heap.class_object(self.owner, FACTORY)?;
                let loader = self
                    .service_loader(
                        Member::new(
                            service_loader::LOADER,
                            "load",
                            "(Ljava/lang/Class;Ljava/lang/ClassLoader;)Ljava/util/ServiceLoader;",
                        ),
                        Null,
                        &[factory, args.first().copied().unwrap_or_default()],
                    )?
                    .ok_or_else(|| Fault::missing(&m))?;
                let instances = self.iterable_items(loader)?;
                let factories = self.list(instances)?;
                self.put(this, "factories", factories)?;
                let global = self.script_bindings()?;
                self.put(this, "global", global)?;
                Null
            }
            (MANAGER, "getEngineFactories") => self.field(this, "factories"),
            (MANAGER, "getBindings") => self.field(this, "global"),
            (MANAGER, "setBindings") => {
                self.put(this, "global", first()?)?;
                Null
            }
            (MANAGER, "getEngineByName" | "getEngineByExtension" | "getEngineByMimeType") => {
                let getter = match m.name {
                    "getEngineByName" => "getNames",
                    "getEngineByExtension" => "getExtensions",
                    _ => "getMimeTypes",
                };
                for factory in self
                    .vm
                    .heap
                    .values(self.field(this, "factories"))?
                    .into_owned()
                {
                    let names = self.virtual_call(factory, getter, "()Ljava/util/List;", &[])?;
                    if self
                        .virtual_call(names, "contains", "(Ljava/lang/Object;)Z", args)?
                        .truth()
                    {
                        let engine = self.virtual_call(
                            factory,
                            "getScriptEngine",
                            "()Ljavax/script/ScriptEngine;",
                            &[],
                        )?;
                        self.virtual_call(
                            engine,
                            "setBindings",
                            "(Ljavax/script/Bindings;I)V",
                            &[self.field(this, "global"), Int(200)],
                        )?;
                        return Ok(Some(engine));
                    }
                }
                Null
            }
            (ABSTRACT | SIMPLE, "<init>") => {
                let bindings = if args.is_empty() {
                    self.script_bindings()?
                } else {
                    first()?
                };
                if bindings == Null {
                    return Err(Fault::null());
                }
                if m.class == SIMPLE {
                    self.put(this, "engine", bindings)?;
                } else {
                    let context = self.script_context(bindings)?;
                    self.put(this, "context", context)?;
                }
                Null
            }
            (ABSTRACT | ENGINE, "getContext") => self.field(this, "context"),
            (ABSTRACT | ENGINE, "setContext") => {
                self.put(this, "context", first()?)?;
                Null
            }
            (ABSTRACT | ENGINE | CONTEXT | SIMPLE, "getBindings" | "setBindings") => {
                let context = if matches!(m.class, CONTEXT | SIMPLE) {
                    this
                } else {
                    self.field(this, "context")
                };
                let key = scope(*args.last().ok_or_else(Fault::null)?)?;
                if m.name == "getBindings" {
                    self.field(context, key)
                } else {
                    self.put(context, key, first()?)?;
                    Null
                }
            }
            (MANAGER | ENGINE | ABSTRACT, "put" | "get") => {
                let bindings = if m.class == MANAGER {
                    self.field(this, "global")
                } else {
                    self.field(self.field(this, "context"), "engine")
                };
                if m.name == "put" {
                    self.map_put(bindings, first()?, arg(args, 1)?)?;
                    Null
                } else {
                    self.virtual_call(
                        bindings,
                        "get",
                        "(Ljava/lang/Object;)Ljava/lang/Object;",
                        args,
                    )?
                }
            }
            (
                CONTEXT | SIMPLE,
                "setAttribute" | "getAttribute" | "removeAttribute" | "getAttributesScope",
            ) => {
                let key = first()?;
                let scopes = if m.name == "setAttribute" {
                    vec![arg(args, 2)?]
                } else if args.len() == 2 {
                    vec![args[1]]
                } else {
                    vec![Int(100), Int(200)]
                };
                for id in scopes {
                    let bindings = self.field(this, scope(id)?);
                    if bindings == Null {
                        continue;
                    }
                    if m.name == "setAttribute" {
                        self.map_put(bindings, key, arg(args, 1)?)?;
                        return Ok(Some(Null));
                    }
                    if self.collection_index(bindings, key)?.is_some() {
                        if m.name == "getAttributesScope" {
                            return Ok(Some(id));
                        }
                        return self
                            .virtual_call(
                                bindings,
                                if m.name == "getAttribute" {
                                    "get"
                                } else {
                                    "remove"
                                },
                                "(Ljava/lang/Object;)Ljava/lang/Object;",
                                &[key],
                            )
                            .map(Some);
                    }
                }
                if m.name == "getAttributesScope" {
                    Int(-1)
                } else {
                    Null
                }
            }
            (ABSTRACT | ENGINE, "eval")
                if args.len() == 1 || m.descriptor.contains("Ljavax/script/Bindings;") =>
            {
                let context = self.field(this, "context");
                let context = if args.len() == 1 {
                    context
                } else {
                    let copy = self.copy_object(context, SIMPLE)?;
                    self.put(copy, "engine", args[1])?;
                    copy
                };
                let input = m.arguments().next().ok_or_else(|| Fault::missing(&m))?;
                self.virtual_call(
                    this,
                    "eval",
                    &format!("({input}Ljavax/script/ScriptContext;)Ljava/lang/Object;"),
                    &[first()?, context],
                )?
            }
            (MAP | BINDINGS, _) => {
                return self.collections(
                    Member::new("java/util/Map", m.name, m.descriptor),
                    this,
                    args,
                );
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}

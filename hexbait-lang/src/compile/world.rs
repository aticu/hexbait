//! Implements logic for worlds, which reference IR state needed to execute IR.

use std::{
    collections::{BTreeMap, HashMap},
    ops::Deref,
    sync::Arc,
};

use crate::compile::{
    FileName, Span,
    ir::{NamedStructRef, Struct, StructTy, Symbol},
};

/// Globally identifies a struct within a world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StructId {
    /// The file the struct resides in.
    pub(crate) file: FileId,
    /// The local ID of the struct within that file.
    pub(crate) local_id: LocalStructId,
}

impl StructId {
    /// The struct ID of the main struct of the only user file.
    ///
    /// This function returns invalid values if there is more than one file.
    pub fn main_struct_of_first_file() -> StructId {
        StructId {
            file: FileId::User(0),
            local_id: LocalStructId { idx: 0 },
        }
    }
}

/// The identifier of a struct within a single file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LocalStructId {
    /// The index into the `Vec<Struct>` of the file.
    pub(crate) idx: usize,
}

/// Identifies a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileId {
    /// References a builtin file.
    Builtin(u16),
    /// References a user file.
    User(u16),
    /// The REPL virtual file.
    Repl,
}

/// A struct in the hexbait languag.
#[derive(Debug)]
pub struct CompiledStruct {
    /// The IR of the struct.
    ir: Struct,
    /// The type of the struct.
    ty: StructTy,
}

impl CompiledStruct {
    /// Creates a new compiled struct.
    pub fn new(ir: Struct, ty: StructTy) -> CompiledStruct {
        CompiledStruct { ir, ty }
    }
}

impl CompiledStruct {
    /// The IR of the struct.
    pub fn ir(&self) -> &Struct {
        &self.ir
    }

    /// The type of the struct.
    pub fn ty(&self) -> &StructTy {
        &self.ty
    }
}

/// A compiled file in the hexbait languag.
#[derive(Debug)]
pub struct CompiledFile {
    /// The name of the file.
    name: FileName,
    /// The content of the file
    content: Box<str>,
    /// The main struct of the file.
    structs: Vec<CompiledStruct>,
}

impl CompiledFile {
    /// Creates a new compiled file.
    pub fn new(name: FileName, content: Box<str>, structs: Vec<CompiledStruct>) -> CompiledFile {
        CompiledFile {
            name,
            content,
            structs,
        }
    }

    /// The name of the file.
    pub fn name(&self) -> &FileName {
        &self.name
    }

    /// The content of the file.
    pub fn content(&self) -> &str {
        &self.content
    }
}

/// The path of a visible struct.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone)]
struct VisibleStructPath {
    /// The path to use for sorting.
    sort_path: String,
    /// The path to display, `Some(_)` only when different from the sort path.
    display_path: Option<String>,
}

impl VisibleStructPath {
    /// The display path of the visible struct path.
    fn display_path(&self) -> &str {
        self.display_path.as_deref().unwrap_or(&self.sort_path)
    }
}

/// The type of a world.
#[derive(Debug)]
pub enum WorldType {
    /// This world contains builtin format definitions.
    Builtin,
    /// This world contains user format definitions.
    User {
        /// The builtin world that can be referenced by this world.
        builtin_world: &'static World,
    },
    /// This world contains REPL content.
    Repl {
        /// The builtin world that can be referenced by this world.
        builtin_world: &'static World,
        /// The user world that can be referenced by this world.
        user_world: Option<Arc<World>>,
    },
}

/// A world where all compiled files live.
#[derive(Debug)]
pub struct World {
    /// The type of this world.
    ty: WorldType,
    /// The files that are contained in this world.
    files: Vec<CompiledFile>,
    /// The resolved paths in the world.
    resolved_paths: HashMap<Span, StructId>,
    /// The rendered paths for outside use.
    visible_structs: BTreeMap<VisibleStructPath, StructId>,
}

impl World {
    /// Creates a new world.
    pub fn new(
        ty: WorldType,
        files: Vec<CompiledFile>,
        resolved_paths: HashMap<Span, StructId>,
    ) -> World {
        let mut visible_structs = BTreeMap::new();

        let mut insert_path = |path: VisibleStructPath, id: StructId| {
            if let Some(other_id) = visible_structs.remove(&path) {
                visible_structs.insert(
                    VisibleStructPath {
                        sort_path: path.sort_path.clone(),
                        display_path: Some(format!("builtin::{}", path.sort_path)),
                    },
                    other_id,
                );
                visible_structs.insert(
                    VisibleStructPath {
                        sort_path: path.sort_path.clone(),
                        display_path: Some(format!("user::{}", path.sort_path)),
                    },
                    id,
                );
            } else {
                visible_structs.insert(path, id);
            }
        };
        let mut add_paths_from_world = |world: &World| {
            for (path, id) in &world.visible_structs {
                insert_path(path.clone(), *id);
            }
        };

        match &ty {
            WorldType::Builtin => (),
            WorldType::User { builtin_world } => add_paths_from_world(builtin_world),
            WorldType::Repl {
                builtin_world,
                user_world,
            } => {
                if let Some(user_world) = user_world.as_deref() {
                    add_paths_from_world(user_world);
                } else {
                    add_paths_from_world(builtin_world);
                }
            }
        }

        for (file_num, file) in files.iter().enumerate() {
            let file_id = match ty {
                WorldType::Builtin => FileId::Builtin(file_num as u16),
                WorldType::User { .. } => FileId::User(file_num as u16),
                WorldType::Repl { .. } => FileId::Repl,
            };

            for (struct_num, r#struct) in file.structs.iter().enumerate() {
                if r#struct.ir.is_private() {
                    // don't expose private structs
                    continue;
                }
                if struct_num == 0 && r#struct.ir.content.is_empty() {
                    // don't expose empty file-level structs
                    continue;
                }

                let local_id = LocalStructId { idx: struct_num };
                let struct_id = StructId {
                    file: file_id,
                    local_id,
                };

                let path = format!(
                    "{}{}",
                    file.name().semantic_name(),
                    if let Some(name) = &r#struct.ir.name {
                        format!("::{name}")
                    } else {
                        String::new()
                    }
                );

                insert_path(
                    VisibleStructPath {
                        sort_path: path.to_string(),
                        display_path: None,
                    },
                    struct_id,
                );
            }
        }

        World {
            ty,
            files,
            resolved_paths,
            visible_structs,
        }
    }

    /// Returns the world that compiled the given span.
    fn world_for(&self, span: Span) -> &World {
        match span.file_id() {
            FileId::Builtin(_) => self.builtin_world(),
            FileId::User(_) => self.user_world(),
            FileId::Repl => self,
        }
    }

    /// Resolves a reference to a named struct.
    pub fn resolve_named_struct_ref(
        &self,
        named_struct_ref: &NamedStructRef,
    ) -> Option<&CompiledStruct> {
        let struct_id = match named_struct_ref {
            NamedStructRef::ById { span: _, struct_id } => struct_id,
            NamedStructRef::ByPath { span, path: _ } => {
                self.world_for(*span).resolved_paths.get(span)?
            }
        };

        self.resolve_struct_id(*struct_id)
    }

    /// The names of structs contained in this world.
    pub fn struct_names(&self) -> impl Iterator<Item = &str> {
        self.visible_structs.keys().map(|name| name.display_path())
    }

    /// Returns the struct with the given name.
    pub fn struct_with_name(&self, name: &str) -> Option<StructId> {
        self.visible_structs
            .iter()
            .find_map(|(struct_name, id)| (struct_name.display_path() == name).then_some(*id))
    }

    /// Returns a reference to the builtin world.
    fn builtin_world(&self) -> &World {
        match &self.ty {
            WorldType::Builtin => self,
            WorldType::User { builtin_world } => builtin_world,
            WorldType::Repl { builtin_world, .. } => builtin_world,
        }
    }

    /// Returns a reference to the user world.
    ///
    /// # Panics
    /// This function panics when there is no user world.
    fn user_world(&self) -> &World {
        match &self.ty {
            WorldType::Builtin => panic!("cannot access user world in builtin world"),
            WorldType::User { .. } => self,
            WorldType::Repl { user_world, .. } => user_world.as_deref().unwrap(),
        }
    }

    /// Resolves the given file ID.
    pub(crate) fn resolve_file_id(&self, file_id: FileId) -> Option<&CompiledFile> {
        assert!(self.can_resolve_file(file_id));

        Some(match file_id {
            FileId::Builtin(idx) => self.builtin_world().files.get(idx as usize)?,
            FileId::User(idx) => self.user_world().files.get(idx as usize)?,
            FileId::Repl => self.files.first()?,
        })
    }

    /// Resolves the given struct ID.
    pub(crate) fn resolve_struct_id(&self, struct_id: StructId) -> Option<&CompiledStruct> {
        assert!(self.can_resolve_file(struct_id.file));

        let file = match struct_id.file {
            FileId::Builtin(idx) => self.builtin_world().files.get(idx as usize)?,
            FileId::User(idx) => self.user_world().files.get(idx as usize)?,
            FileId::Repl => self.files.first()?,
        };

        file.structs.get(struct_id.local_id.idx)
    }

    /// Whether the world can resolve the given file ID.
    pub(crate) fn can_resolve_file(&self, file_id: FileId) -> bool {
        match &self.ty {
            WorldType::Builtin => matches!(file_id, FileId::Builtin(_)),
            WorldType::User { .. } => matches!(file_id, FileId::User(_) | FileId::Builtin(_)),
            WorldType::Repl { user_world, .. } => {
                if user_world.is_some() {
                    matches!(file_id, FileId::Repl | FileId::User(_) | FileId::Builtin(_))
                } else {
                    matches!(file_id, FileId::Repl | FileId::Builtin(_))
                }
            }
        }
    }

    /// Resolves the given path in this world.
    ///
    /// The returned `bool` is `true` if the name resolution was ambiguous.
    pub(crate) fn resolve_path(&self, path: &[Symbol]) -> Result<(StructId, bool), ResolvePathErr> {
        enum Disambiguator {
            None,
            Builtin,
            User,
        }

        let (disambiguator, components) = if path[0].as_str() == "builtin" {
            (Disambiguator::Builtin, &path[1..])
        } else if path[0].as_str() == "user" {
            (Disambiguator::User, &path[1..])
        } else {
            (Disambiguator::None, path)
        };

        let (main_world, second_world) = match &self.ty {
            WorldType::Builtin => match disambiguator {
                Disambiguator::None | Disambiguator::Builtin => (self, None),
                Disambiguator::User => return Err(ResolvePathErr::NotSupportedByWorld),
            },
            WorldType::User { builtin_world } => match disambiguator {
                Disambiguator::None => (*builtin_world, Some(self)),
                Disambiguator::Builtin => (*builtin_world, None),
                Disambiguator::User => (self, None),
            },
            WorldType::Repl {
                builtin_world,
                user_world,
            } => match disambiguator {
                Disambiguator::None => (*builtin_world, user_world.as_deref()),
                Disambiguator::Builtin => (*builtin_world, None),
                Disambiguator::User => {
                    if let Some(user_world) = user_world {
                        (&**user_world, None)
                    } else {
                        return Err(ResolvePathErr::FileOrStructNotFound);
                    }
                }
            },
        };

        let resolve_in_world = |world: &World| {
            let file_id = world
                .files
                .iter()
                .position(|file| file.name.semantic_name() == components[0].as_str())
                .ok_or(ResolvePathErr::FileOrStructNotFound)?;
            let local_id = if let Some(name) = components.get(1) {
                world.files[file_id]
                    .structs
                    .iter()
                    .position(|s| s.ir.name.as_deref() == Some(name.as_str()))
                    .ok_or(ResolvePathErr::FileOrStructNotFound)?
            } else {
                // default to the main struct
                0
            };

            if world.files[file_id].structs[local_id].ir.is_private() {
                return Err(ResolvePathErr::PrivateStruct);
            }

            let file_id = match &world.ty {
                WorldType::Builtin => FileId::Builtin(file_id as u16),
                WorldType::User { .. } => FileId::User(file_id as u16),
                WorldType::Repl { .. } => unreachable!(),
            };
            Ok(StructId {
                file: file_id,
                local_id: LocalStructId { idx: local_id },
            })
        };

        if let Some(second_world) = second_world {
            match (resolve_in_world(main_world), resolve_in_world(second_world)) {
                // the second world is always the user world and gets precedence
                (Ok(_), Ok(struct_id)) => Ok((struct_id, true)),
                (Ok(struct_id), Err(_)) | (Err(_), Ok(struct_id)) => Ok((struct_id, false)),
                (Err(err), Err(_)) => Err(err),
            }
        } else {
            resolve_in_world(main_world).map(|struct_id| (struct_id, false))
        }
    }
}

/// The errors that can occur while resolving a path.
#[derive(Debug)]
pub enum ResolvePathErr {
    /// The path type is not supported by the world and cannot be resolved by it.
    NotSupportedByWorld,
    /// The path resolved to a private struct.
    PrivateStruct,
    /// The file or struct with the given name was not found.
    FileOrStructNotFound,
}

/// A reference to a world.
#[derive(Debug, Clone)]
pub enum WorldRef {
    /// A reference to a static world.
    Static(&'static World),
    /// A reference to a dynamic world.
    Dynamic(Arc<World>),
}

impl Deref for WorldRef {
    type Target = World;

    fn deref(&self) -> &Self::Target {
        match self {
            WorldRef::Static(world) => world,
            WorldRef::Dynamic(world) => world,
        }
    }
}

impl From<&'static World> for WorldRef {
    fn from(value: &'static World) -> Self {
        WorldRef::Static(value)
    }
}

impl From<Arc<World>> for WorldRef {
    fn from(value: Arc<World>) -> Self {
        WorldRef::Dynamic(value)
    }
}

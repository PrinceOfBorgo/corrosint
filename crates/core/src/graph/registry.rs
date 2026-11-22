use {
    super::node::{Node, NodeInstance, NodeType},
    anyhow::{Result, bail},
    std::{collections::HashMap, sync::Arc},
};

/// The set of node types known to a frontend.
#[derive(Default)]
pub struct Registry {
    types: Vec<Arc<NodeType>>,
    by_kind: HashMap<&'static str, usize>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a node type.
    ///
    /// # Panics
    ///
    /// If another node type with the same `kind` is already registered.
    pub fn register<N: Node>(&mut self, node: N) -> &mut Self {
        if let Err(error) = self.insert(Arc::new(NodeType::new(node))) {
            panic!("{error}");
        }
        self
    }

    /// Adds a node type, failing if its `kind` is already registered.
    pub fn insert(&mut self, node_type: Arc<NodeType>) -> Result<&mut Self> {
        let kind = node_type.kind();
        if self.by_kind.contains_key(kind) {
            bail!("node kind `{kind}` registered twice");
        }
        self.by_kind.insert(kind, self.types.len());
        self.types.push(node_type);
        Ok(self)
    }

    pub fn get(&self, kind: &str) -> Option<&Arc<NodeType>> {
        self.by_kind.get(kind).map(|&index| &self.types[index])
    }

    /// Node types in registration order.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<NodeType>> {
        self.types.iter()
    }

    /// Distinct categories in registration order.
    pub fn categories(&self) -> Vec<&'static str> {
        let mut categories = Vec::new();
        for node_type in &self.types {
            let category = node_type.info().category;
            if !categories.contains(&category) {
                categories.push(category);
            }
        }
        categories
    }

    pub fn instantiate(&self, kind: &str) -> Option<NodeInstance> {
        self.get(kind).map(|node_type| NodeInstance::new(node_type))
    }
}

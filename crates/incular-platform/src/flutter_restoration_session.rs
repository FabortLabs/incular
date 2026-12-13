//! Writable Flutter bucket trees. This opt-in store preserves the raw
//! binary bucket shape without changing Incular's native persistence.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
};

use crate::{
    FlutterRestorationBucket,
    message_codecs::{MessageCodecError, MessageValue, StandardMessageCodec},
};

/// Whether the standard restoration codec can encode this value in a debug
/// build. Like Flutter's diagnostic, this returns false in release builds.
/// A false result does not modify or dirty any restoration bucket.
///
/// Arbitrary Rust objects are rejected by the wire-value type:
///
/// ```compile_fail,E0308
/// use incular_platform::debug_is_serializable_for_restoration;
/// struct AppObject;
/// debug_is_serializable_for_restoration(&AppObject);
/// ```
#[must_use]
pub fn debug_is_serializable_for_restoration(value: &MessageValue) -> bool {
    cfg!(debug_assertions) && StandardMessageCodec::encode_message(value).is_ok()
}

/// Optional diagnostic identity associated with a bucket's live owner.
pub type FlutterRestorationDebugOwner = Rc<dyn Any>;

#[derive(Debug, thiserror::Error)]
pub enum FlutterRestorationBucketError {
    #[error("restoration bucket {0:?} was already disposed")]
    Disposed(String),
    #[error("multiple owners claimed child {child:?} of bucket {parent:?}")]
    DuplicateClaim { parent: String, child: String },
    #[error("bucket {parent:?} already has unclaimed saved data for {child:?}")]
    UnclaimedSavedChild { parent: String, child: String },
    #[error("cannot attach a restoration bucket from a different session")]
    DifferentSession,
    #[error("cannot adopt a restoration session's root")]
    AdoptRoot,
    #[error("cannot adopt a restoration bucket into its own subtree")]
    AncestryCycle,
    #[error(transparent)]
    Codec(#[from] MessageCodecError),
}

type Node = Rc<RefCell<Bucket>>;
type WeakNode = Weak<RefCell<Bucket>>;

struct Bucket {
    id: String,
    owner: Option<FlutterRestorationDebugOwner>,
    parent: WeakNode,
    values: BTreeMap<String, MessageValue>,
    children: BTreeMap<String, Node>,
    pending: BTreeMap<String, Vec<Node>>,
    claimed: bool,
    disposed: bool,
}

impl Bucket {
    fn new(id: String, claimed: bool, owner: Option<FlutterRestorationDebugOwner>) -> Self {
        Self {
            id,
            owner,
            parent: Weak::new(),
            values: BTreeMap::new(),
            children: BTreeMap::new(),
            pending: BTreeMap::new(),
            claimed,
            disposed: false,
        }
    }

    fn check(&self) -> Result<(), FlutterRestorationBucketError> {
        if self.disposed {
            Err(FlutterRestorationBucketError::Disposed(self.id.clone()))
        } else {
            Ok(())
        }
    }
}

struct Session {
    root: Node,
    dirty: Cell<bool>,
    active: Cell<bool>,
    replacing: Cell<bool>,
    on_dirty: Option<Rc<dyn Fn()>>,
}

/// Mutable session seeded from a binary snapshot. A session follows
/// Flutter's bucket ownership rules rather than native restoration leases.
#[derive(Clone)]
pub struct FlutterRestorationSession(Rc<Session>);

impl FlutterRestorationSession {
    #[must_use]
    pub fn new(
        snapshot: Option<&FlutterRestorationBucket>,
        owner: Option<FlutterRestorationDebugOwner>,
    ) -> Self {
        Self::with_dirty_notifier(snapshot, owner, None)
    }

    pub(crate) fn with_dirty_notifier(
        snapshot: Option<&FlutterRestorationBucket>,
        owner: Option<FlutterRestorationDebugOwner>,
        on_dirty: Option<Rc<dyn Fn()>>,
    ) -> Self {
        let root = Rc::new(RefCell::new(Bucket::new("root".into(), true, owner)));
        if let Some(snapshot) = snapshot {
            load_snapshot(&root, snapshot);
        }
        Self(Rc::new(Session {
            root,
            dirty: Cell::new(false),
            active: Cell::new(true),
            replacing: Cell::new(false),
            on_dirty,
        }))
    }

    #[must_use]
    pub fn root(&self) -> FlutterRestorationBucketHandle {
        FlutterRestorationBucketHandle {
            node: self.0.root.clone(),
            session: Rc::downgrade(&self.0),
        }
    }

    /// Creates an unattached bucket. Its mutations are not published until
    /// a live bucket in this session adopts it.
    #[must_use]
    pub fn empty_bucket(
        &self,
        id: impl Into<String>,
        owner: Option<FlutterRestorationDebugOwner>,
    ) -> FlutterRestorationBucketHandle {
        FlutterRestorationBucketHandle {
            node: Rc::new(RefCell::new(Bucket::new(id.into(), true, owner))),
            session: Rc::downgrade(&self.0),
        }
    }

    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.0.dirty.get()
    }

    pub(crate) fn retire(&self) {
        // Existing child owners remain usable but are detached; only the
        // channel-owned root is disposed when the engine replaces its tree.
        self.0.active.set(false);
        let _ = self.root().dispose();
        self.0.dirty.set(false);
    }

    pub(crate) fn set_replacing(&self, replacing: bool) {
        self.0.replacing.set(replacing);
    }

    /// Reads the attached raw bucket graph. A competing claim remains private
    /// until the incumbent releases that address.
    pub fn raw_data(&self) -> Result<MessageValue, FlutterRestorationBucketError> {
        self.0.root.borrow().check()?;
        wire_data(&self.0.root, 0, false)
    }

    /// Serializes one dirty frame, or errors without clearing the dirty bit
    /// while two live owners still claim the same address.
    pub fn flush(&self) -> Result<Option<Vec<u8>>, FlutterRestorationBucketError> {
        let data = self.prepare_flush()?;
        self.acknowledge_flush();
        Ok(data)
    }

    pub(crate) fn prepare_flush(&self) -> Result<Option<Vec<u8>>, FlutterRestorationBucketError> {
        self.0.root.borrow().check()?;
        if !self.is_dirty() {
            return Ok(None);
        }
        let raw = wire_data(&self.0.root, 0, true)?;
        Ok(StandardMessageCodec::encode_message(&raw)?)
    }

    pub(crate) fn acknowledge_flush(&self) {
        self.0.dirty.set(false);
    }
}

fn load_snapshot(target: &Node, snapshot: &FlutterRestorationBucket) {
    let mut bucket = target.borrow_mut();
    bucket.values.clone_from(&snapshot.values);
    for (id, child) in &snapshot.children {
        let mut loaded = Bucket::new(id.clone(), false, None);
        loaded.parent = Rc::downgrade(target);
        let loaded = Rc::new(RefCell::new(loaded));
        load_snapshot(&loaded, child);
        bucket.children.insert(id.clone(), loaded);
    }
}

fn wire_data(
    node: &Node,
    depth: usize,
    reject_duplicate_claims: bool,
) -> Result<MessageValue, FlutterRestorationBucketError> {
    // Each descendant consumes two StandardMessageCodec map levels:
    // the bucket and its parent's child map. Bound recursion before
    // constructing the wire value, not just while encoding it.
    if depth > 63 {
        return Err(MessageCodecError::TooDeep.into());
    }
    let node = node.borrow();
    if reject_duplicate_claims && let Some((child, _)) = node.pending.first_key_value() {
        return Err(FlutterRestorationBucketError::DuplicateClaim {
            parent: node.id.clone(),
            child: child.clone(),
        });
    }
    let mut fields = Vec::with_capacity(2);
    if !node.values.is_empty() {
        fields.push((
            MessageValue::String("v".into()),
            MessageValue::Map(
                node.values
                    .iter()
                    .map(|(key, value)| (MessageValue::String(key.clone()), value.clone()))
                    .collect(),
            ),
        ));
    }
    if !node.children.is_empty() {
        let children = node
            .children
            .iter()
            .map(|(key, child)| {
                Ok((
                    MessageValue::String(key.clone()),
                    wire_data(child, depth + 1, reject_duplicate_claims)?,
                ))
            })
            .collect::<Result<Vec<_>, FlutterRestorationBucketError>>()?;
        fields.push((
            MessageValue::String("c".into()),
            MessageValue::Map(children),
        ));
    }
    Ok(MessageValue::Map(fields))
}

/// A stable live bucket. Clones refer to the same object; disposing one
/// invalidates all clones without withdrawing unrelated buckets.
#[derive(Clone)]
pub struct FlutterRestorationBucketHandle {
    node: Node,
    session: Weak<Session>,
}

impl FlutterRestorationBucketHandle {
    #[must_use]
    pub fn is_same_bucket(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.node, &other.node)
    }

    /// Whether the attached generation is being restored this frame.
    pub fn is_replacing(&self) -> Result<bool, FlutterRestorationBucketError> {
        self.node.borrow().check()?;
        Ok(self
            .attached_session()
            .is_some_and(|session| session.replacing.get()))
    }

    pub fn restoration_id(&self) -> Result<String, FlutterRestorationBucketError> {
        let node = self.node.borrow();
        node.check()?;
        Ok(node.id.clone())
    }

    pub fn debug_owner(
        &self,
    ) -> Result<Option<FlutterRestorationDebugOwner>, FlutterRestorationBucketError> {
        let node = self.node.borrow();
        node.check()?;
        Ok(node.owner.clone())
    }

    pub fn read(&self, key: &str) -> Result<Option<MessageValue>, FlutterRestorationBucketError> {
        let node = self.node.borrow();
        node.check()?;
        Ok(node.values.get(key).cloned())
    }

    pub fn contains(&self, key: &str) -> Result<bool, FlutterRestorationBucketError> {
        let node = self.node.borrow();
        node.check()?;
        Ok(node.values.contains_key(key))
    }

    pub fn write(
        &self,
        key: impl Into<String>,
        value: MessageValue,
    ) -> Result<bool, FlutterRestorationBucketError> {
        let key = key.into();
        let mut node = self.node.borrow_mut();
        node.check()?;
        if node
            .values
            .get(&key)
            .is_some_and(|stored| flutter_write_equal(stored, &value))
        {
            return Ok(false);
        }
        node.values.insert(key, value);
        drop(node);
        self.mark_dirty();
        Ok(true)
    }

    pub fn remove(&self, key: &str) -> Result<Option<MessageValue>, FlutterRestorationBucketError> {
        let mut node = self.node.borrow_mut();
        node.check()?;
        let result = node.values.remove(key);
        drop(node);
        if result.is_some() {
            self.mark_dirty();
        }
        Ok(result)
    }

    /// Claims stored data without dirtying it. A new address gets an empty
    /// bucket. If another owner currently holds the address, the new bucket
    /// is staged privately until that owner releases it in this frame.
    pub fn claim_child(
        &self,
        id: impl Into<String>,
        owner: Option<FlutterRestorationDebugOwner>,
    ) -> Result<Self, FlutterRestorationBucketError> {
        let id = id.into();
        let parent = self.node.borrow();
        parent.check()?;
        if let Some(child) = parent.children.get(&id) {
            let mut child_node = child.borrow_mut();
            if !child_node.claimed {
                child_node.claimed = true;
                child_node.owner = owner;
                return Ok(Self {
                    node: child.clone(),
                    session: self.session.clone(),
                });
            }
        }
        drop(parent);
        let child = Rc::new(RefCell::new(Bucket::new(id, true, owner)));
        attach(&self.node, &child);
        self.mark_dirty();
        Ok(Self {
            node: child,
            session: self.session.clone(),
        })
    }

    /// Changes this bucket's ID without replacing its owner or values.
    /// An occupied live ID defers the conflict until serialization.
    pub fn rename(&self, id: impl Into<String>) -> Result<bool, FlutterRestorationBucketError> {
        let id = id.into();
        let parent = {
            let node = self.node.borrow();
            node.check()?;
            if node.id == id {
                return Ok(false);
            }
            node.parent.upgrade()
        };
        if let Some(parent) = parent {
            check_destination(&parent, &id)?;
            self.mark_dirty();
            disconnect(&self.node);
            self.node.borrow_mut().id = id;
            attach(&parent, &self.node);
        } else {
            self.node.borrow_mut().id = id;
        }
        Ok(true)
    }

    /// Moves a live child and its subtree into this bucket. An occupied
    /// live ID must be released before the next flush.
    pub fn adopt_child(&self, child: &Self) -> Result<bool, FlutterRestorationBucketError> {
        self.node.borrow().check()?;
        child.node.borrow().check()?;
        if !self.session.ptr_eq(&child.session) {
            return Err(FlutterRestorationBucketError::DifferentSession);
        }
        if self
            .session
            .upgrade()
            .is_some_and(|session| Rc::ptr_eq(&session.root, &child.node))
        {
            return Err(FlutterRestorationBucketError::AdoptRoot);
        }
        let (id, old_parent) = {
            let node = child.node.borrow();
            (node.id.clone(), node.parent.upgrade())
        };
        if old_parent.is_some_and(|parent| Rc::ptr_eq(&parent, &self.node)) {
            return Ok(false);
        }
        let mut ancestor = Some(self.node.clone());
        while let Some(node) = ancestor {
            if Rc::ptr_eq(&node, &child.node) {
                return Err(FlutterRestorationBucketError::AncestryCycle);
            }
            ancestor = node.borrow().parent.upgrade();
        }
        check_destination(&self.node, &id)?;
        child.mark_dirty();
        disconnect(&child.node);
        attach(&self.node, &child.node);
        self.mark_dirty();
        Ok(true)
    }

    /// Removes this bucket from its parent. Descendant claimants retain
    /// detached handles, while their data leaves the published hierarchy.
    pub fn dispose(&self) -> Result<(), FlutterRestorationBucketError> {
        self.node.borrow().check()?;
        self.mark_dirty();
        disconnect(&self.node);
        let mut node = self.node.borrow_mut();
        for (_, child) in std::mem::take(&mut node.children) {
            child.borrow_mut().parent = Weak::new();
        }
        for (_, pending) in std::mem::take(&mut node.pending) {
            for child in pending {
                child.borrow_mut().parent = Weak::new();
            }
        }
        node.values.clear();
        node.owner = None;
        node.disposed = true;
        Ok(())
    }

    fn attached_session(&self) -> Option<Rc<Session>> {
        let session = self
            .session
            .upgrade()
            .filter(|session| session.active.get())?;
        let mut at = self.node.clone();
        loop {
            if Rc::ptr_eq(&at, &session.root) {
                return Some(session);
            }
            let parent = at.borrow().parent.upgrade()?;
            at = parent;
        }
    }

    fn mark_dirty(&self) {
        if let Some(session) = self.attached_session()
            && !session.dirty.replace(true)
            && let Some(on_dirty) = &session.on_dirty
        {
            on_dirty();
        }
    }
}

// Dart suppresses writes to the same scalar, including equal int/double
// pairs. Lists, maps and typed buffers use identity instead of deep equality.
// MessageValue owns its collection, so a new owned write is a distinct object.
fn flutter_write_equal(stored: &MessageValue, incoming: &MessageValue) -> bool {
    use MessageValue::{
        Bool, Bytes, Float, Float32List, Float64List, Int, Int32List, Int64List, List, Map, Null,
        String,
    };
    match (stored, incoming) {
        (Int(int), Float(float)) | (Float(float), Int(int)) => *int as f64 == *float,
        (
            Bytes(_) | Int32List(_) | Int64List(_) | Float32List(_) | Float64List(_) | List(_)
            | Map(_),
            _,
        ) => false,
        (Null | Bool(_) | Int(_) | Float(_) | String(_), _) => stored == incoming,
    }
}

// Claiming can consume unclaimed saved data; moving a different bucket
// over it cannot. Validate before disconnection so an error preserves both trees.
fn check_destination(parent: &Node, id: &str) -> Result<(), FlutterRestorationBucketError> {
    let parent = parent.borrow();
    if parent
        .children
        .get(id)
        .is_some_and(|node| !node.borrow().claimed)
    {
        return Err(FlutterRestorationBucketError::UnclaimedSavedChild {
            parent: parent.id.clone(),
            child: id.into(),
        });
    }
    Ok(())
}

fn attach(parent: &Node, child: &Node) {
    let id = {
        let mut child = child.borrow_mut();
        child.parent = Rc::downgrade(parent);
        child.id.clone()
    };
    let mut parent = parent.borrow_mut();
    let parent = &mut *parent;
    match parent.children.entry(id) {
        std::collections::btree_map::Entry::Vacant(slot) => {
            slot.insert(child.clone());
        }
        std::collections::btree_map::Entry::Occupied(slot) => parent
            .pending
            .entry(slot.key().clone())
            .or_default()
            .push(child.clone()),
    }
}

fn disconnect(node: &Node) {
    let (parent, id) = {
        let mut node = node.borrow_mut();
        let parent = std::mem::take(&mut node.parent).upgrade();
        (parent, node.id.clone())
    };
    let Some(parent) = parent else { return };
    let mut parent = parent.borrow_mut();
    if parent
        .children
        .get(&id)
        .is_some_and(|child| Rc::ptr_eq(child, node))
    {
        parent.children.remove(&id);
        let next = parent.pending.get_mut(&id).and_then(Vec::pop);
        if let Some(next) = next {
            parent.children.insert(id.clone(), next);
        }
    } else if let Some(competitors) = parent.pending.get_mut(&id) {
        competitors.retain(|child| !Rc::ptr_eq(child, node));
    }
    if parent.pending.get(&id).is_some_and(Vec::is_empty) {
        parent.pending.remove(&id);
    }
}

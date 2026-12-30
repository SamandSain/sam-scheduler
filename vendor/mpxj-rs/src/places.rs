//! SAM Scheduler's change (see README.md): where the item with a unique ID stands in a list, so that the list is not searched each time.
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// Places by unique ID, as of the last search. Only a hint: IDs change and items move, so the item found there is checked.
#[derive(Clone, Debug, Default)]
pub(crate) struct Places {
    /// How long the list was when all its places were noted, and the first place of each ID.
    known: RefCell<(usize, HashMap<i32, usize>)>,
}

impl Places {
    /// The first item with the ID, as a search from the start finds it.
    pub(crate) fn find<T>(&self, items: &[Rc<RefCell<T>>], id: i32, read: impl Fn(&Rc<RefCell<T>>) -> Option<i32>) -> Option<Rc<RefCell<T>>> {
        let hint = self.known.borrow().1.get(&id).copied();
        if let Some(item) = hint.and_then(|at| items.get(at)).filter(|item| read(item) == Some(id)) {
            return Some(Rc::clone(item));
        }
        let at = items.iter().position(|item| read(item) == Some(id))?;
        let mut known = self.known.borrow_mut();
        if known.0 == items.len() {
            known.1.insert(id, at);
        } else {
            known.0 = items.len();
            known.1.clear();
            for (at, item) in items.iter().enumerate() {
                if let Some(id) = read(item) {
                    known.1.entry(id).or_insert(at);
                }
            }
        }
        Some(Rc::clone(&items[at]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_found_after_ids_change_and_items_move() {
        let mut items: Vec<Rc<RefCell<i32>>> = (0..50).map(|n| Rc::new(RefCell::new(n))).collect();
        let places = Places::default();
        let read = |item: &Rc<RefCell<i32>>| item.try_borrow().ok().map(|n| *n);
        let found = |places: &Places, items: &[Rc<RefCell<i32>>], id| places.find(items, id, read).map(|item| *item.borrow());
        assert_eq!(found(&places, &items, 7), Some(7));
        *items[7].borrow_mut() = 107;
        assert_eq!((found(&places, &items, 7), found(&places, &items, 107)), (None, Some(107)));
        items.remove(0);
        assert_eq!((found(&places, &items, 49), found(&places, &items, 0)), (Some(49), None));
        items.push(Rc::new(RefCell::new(500)));
        assert_eq!((found(&places, &items, 500), found(&places, &items, 107)), (Some(500), Some(107)));
        // One that is being changed is passed over, as before.
        let changing = items[3].borrow_mut();
        assert_eq!(found(&places, &items, *changing), None);
    }
}

//! The local workspace: it never exists in the browser (an empty enum), so its methods cannot run.
use crate::NO_WORKSPACE;
use std::path::Path;

pub enum Workspace {}

impl Workspace {
    pub fn open(_path: &Path) -> Result<Self, String> {
        Err(NO_WORKSPACE.into())
    }

    pub fn create(_path: &Path) -> Result<Self, String> {
        Err(NO_WORKSPACE.into())
    }

    pub fn open_read_only(_path: &Path) -> Result<Self, String> {
        Err(NO_WORKSPACE.into())
    }
}

mod admin_preferences_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::admin_preferences::Preferences;
    impl Workspace {
        pub fn admin_preferences(&self) -> Result<Preferences, String> {
            match *self {}
        }
    }
}

mod calendars_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use crate::GlobalCalendar;
    impl Workspace {
        pub fn global_calendars(&self) -> Result<Vec<(String,GlobalCalendar)>, String> {
            match *self {}
        }
    }
}

mod categories_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::categories::Saved;
    impl Workspace {
        pub fn admin_categories(&self) -> Result<Saved, String> {
            match *self {}
        }
    }
}

mod cpp_templates_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::cpp::Change;
    use sam_domain::cpp::Library;
    use sam_domain::cpp::Review;
    impl Workspace {
        pub fn commit_cpp_templates(&mut self, change: &Change, approval: &str) -> Result<Library, String> {
            match *self {}
        }
        pub fn cpp_templates(&self) -> Result<Library, String> {
            match *self {}
        }
        pub fn preview_cpp_templates(&self, change: &Change) -> Result<Review, String> {
            match *self {}
        }
    }
}

mod currencies_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::currencies::Saved;
    impl Workspace {
        pub fn currency_dictionary(&self) -> Result<Saved, String> {
            match *self {}
        }
    }
}

mod enterprise_codes_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::enterprise_codes::Saved;
    impl Workspace {
        pub fn enterprise_codes(&self) -> Result<Saved, String> {
            match *self {}
        }
    }
}

mod eps_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::eps::Change;
    use sam_domain::eps::Directory;
    impl Workspace {
        pub fn apply_eps(&mut self, change: Change) -> Result<Directory, String> {
            match *self {}
        }
        pub fn eps_directory(&self) -> Result<Directory, String> {
            match *self {}
        }
        pub fn rename_eps_root(&mut self, expected_revision: i64, id: &str, name: &str) -> Result<Directory, String> {
            match *self {}
        }
    }
}

mod export_base_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use crate::export_base::StoredExportBase;
    impl Workspace {
        pub fn export_base(&self, project: &str) -> Result<Option<StoredExportBase>, String> {
            match *self {}
        }
    }
}

mod external_applications_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::external_applications::ExternalLink;
    use sam_domain::external_applications::Links;
    impl Workspace {
        pub fn external_applications(&self) -> Result<Links, String> {
            match *self {}
        }
        pub fn save_external_applications(&mut self, expected_revision: i64, links: &[ExternalLink]) -> Result<Links, String> {
            match *self {}
        }
    }
}

mod finance_dictionary_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::finance_dictionary::Saved;
    impl Workspace {
        pub fn finance_dictionary(&self) -> Result<Saved, String> {
            match *self {}
        }
    }
}

mod global_dictionaries_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::global_dictionaries::GlobalDictionaries;
    impl Workspace {
        pub fn global_dictionaries(&self) -> Result<GlobalDictionaries, String> {
            match *self {}
        }
    }
}

mod global_layouts_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::layouts::ActivityLayouts;
    use std::collections::BTreeMap;
    use sam_domain::global_layouts::GlobalLayouts;
    use sam_domain::layouts::NamedFilter;
    impl Workspace {
        pub fn global_layouts(&self) -> Result<GlobalLayouts, String> {
            match *self {}
        }
        pub fn save_global_filters(&mut self, expected_revision: i64, filters: &BTreeMap<String, NamedFilter>, user_filters: &BTreeMap<String, NamedFilter>) -> Result<GlobalLayouts, String> {
            match *self {}
        }
        pub fn save_global_layouts(&mut self, expected_revision: i64, layouts: &ActivityLayouts) -> Result<GlobalLayouts, String> {
            match *self {}
        }
    }
}

mod lib_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use std::path::Path;
    use sam_domain::workspace::ProjectState;
    use crate::ProjectSummary;
    use crate::Record;
    impl Workspace {
        pub fn backup(&self, path: &Path) -> Result<(), String> {
            match *self {}
        }
        pub fn check_schedule_settings(&self, project: &str) -> Result<Option<(sam_domain::check_schedule::Settings, String)>, String> {
            match *self {}
        }
        pub fn commit_check_schedule_settings(&mut self, project: &str, revision: i64, expected: Option<&str>, settings: &sam_domain::check_schedule::Settings, approved: &str) -> Result<String, String> {
            match *self {}
        }
        pub fn history(&self, id: &str) -> Result<Vec<i64>, String> {
            match *self {}
        }
        pub fn list(&self) -> Result<Vec<ProjectSummary>, String> {
            match *self {}
        }
        pub fn load(&self, id: &str) -> Result<Record, String> {
            match *self {}
        }
        pub fn load_project_group(&self, ids: &[&str]) -> Result<Vec<Record>, String> {
            match *self {}
        }
        pub fn load_revision(&self, id: &str, revision: i64) -> Result<ProjectState, String> {
            match *self {}
        }
        pub fn path(&self) -> &Path {
            match *self {}
        }
        pub fn preview_check_schedule_settings(&self, project: &str, revision: i64, expected: Option<&str>, settings: &sam_domain::check_schedule::Settings) -> Result<String, String> {
            match *self {}
        }
        pub fn save_project_with_specifications(&mut self, expected: i64, state: &ProjectState, changed: bool, pins: &[(&sam_domain::planner_profiles::SpecificationPin, &sam_domain::global_change::Rule)]) -> Result<i64, String> {
            match *self {}
        }
    }
}

mod locks_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use crate::locks::Lock;
    impl Workspace {
        pub fn project_lock(&self, project_id: &str) -> Result<Option<Lock>, String> {
            match *self {}
        }
        pub fn require_local_project_writable(&self, project_id: &str) -> Result<(), String> {
            match *self {}
        }
    }
}

mod new_project_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::new_project::Preview;
    use sam_domain::workspace::ProjectState;
    use sam_domain::new_project::Receipt;
    use sam_domain::new_project::Request;
    impl Workspace {
        pub fn commit_new_project(&mut self, request: &Request, state: &ProjectState, approved: &str) -> Result<Receipt, String> {
            match *self {}
        }
        pub fn local_project_creation_dates(&self) -> Result<std::collections::BTreeMap<String, String>, String> {
            match *self {}
        }
        pub fn preview_new_project(&self, request: &Request, state: &ProjectState) -> Result<Preview, String> {
            match *self {}
        }
    }
}

mod obs_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::obs::Change;
    use sam_domain::obs::Directory;
    impl Workspace {
        pub fn apply_obs(&mut self, change: &Change) -> Result<Directory, String> {
            match *self {}
        }
        pub fn obs(&self) -> Result<Directory, String> {
            match *self {}
        }
    }
}

mod planner_profiles_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::planner_profiles::Listing;
    use sam_domain::planner_profiles::Preview;
    use sam_domain::planner_profiles::Request;
    impl Workspace {
        pub fn commit_planner_profiles(&mut self, request: &Request, approved: &str) -> Result<Preview, String> {
            match *self {}
        }
        pub fn planner_profiles(&self) -> Result<Listing, String> {
            match *self {}
        }
        pub fn preview_planner_profiles(&self, request: &Request) -> Result<Preview, String> {
            match *self {}
        }
        pub fn seed_delivered_global_changes(&mut self) -> Result<(), String> {
            match *self {}
        }
    }
}

mod portfolios_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::portfolios::Change;
    use sam_domain::portfolios::Directory;
    use sam_domain::portfolios::Listing;
    use sam_domain::portfolios::ProjectFacts;
    impl Workspace {
        pub fn apply_portfolios(&mut self, change: &Change) -> Result<Directory, String> {
            match *self {}
        }
        pub fn portfolio_facts(&self) -> Result<Vec<ProjectFacts>, String> {
            match *self {}
        }
        pub fn portfolio_listing(&self) -> Result<Listing, String> {
            match *self {}
        }
    }
}

mod stored_images_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::stored_images::Images;
    impl Workspace {
        pub fn save_stored_images(&mut self, expected_revision: i64, images: &[sam_domain::stored_images::StoredImage]) -> Result<Images, String> {
            match *self {}
        }
        pub fn stored_images(&self) -> Result<Images, String> {
            match *self {}
        }
    }
}

mod user_preferences_methods {
    #![allow(unused_imports)]
    use crate::{Workspace};
    use sam_domain::user_preferences::Change;
    use sam_domain::user_preferences::Preferences;
    impl Workspace {
        pub fn apply_user_preferences(&mut self, change: &Change) -> Result<(Preferences, Vec<String>), String> {
            match *self {}
        }
        pub fn user_preferences(&self) -> Result<Preferences, String> {
            match *self {}
        }
    }
}

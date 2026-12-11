//! Word lists used by the protected-list checks.

/// Words imitators add around a protected name, a user name or a brand in a
/// domain. Lower-case; kept short on purpose: every word here can turn
/// "name + word" into a finding.
#[rustfmt::skip]
pub(crate) const AFFIXES: &[&str] = &[
    // The words `impersonates` has always ignored.
    "support", "official", "admin", "administrator", "help", "helpdesk",
    "helper", "team", "real", "the", "mod", "moderator", "service",
    "care", "desk", "staff", "agent", "manager", "ceo", "owner", "founder",
    "customer", "customercare", "assistance", "assist", "verify",
    "verified", "security", "recovery", "claim", "airdrop", "bot",
    // Staff and company roles.
    "hr", "jobs", "job", "careers", "career", "recruiting", "recruitment",
    "recruiter", "hiring", "talent", "admins", "mods", "moderation",
    "services", "customerservice", "customersupport", "supportteam",
    "billing", "payments", "payment", "pay", "refund", "refunds",
    "sales", "office", "hq", "center", "centre", "community", "channel", "news", "info",
    "contact",
    "trust", "safety", "legal", "compliance", "abuse", "partner", "partners",
    // Accounts and sign-in.
    "login", "signin", "logon", "auth", "sso", "account", "accounts",
    "secure", "verification", "confirm", "update", "alert", "alerts",
    "notice", "portal", "online", "app", "apps", "web", "site", "mail",
    "email", "my", "get",
    // Money and giveaways.
    "wallet", "exchange", "bonus", "promo", "giveaway", "rewards", "reward",
    "gift", "gifts", "free", "shop", "store",
];

/// Given names common enough that a single one, protected on its own, will
/// be shared by many honest people. Lower-case, sorted.
#[rustfmt::skip]
pub(crate) const FIRST_NAMES: &[&str] = &[
    "aaron", "abdul", "abigail", "adam", "adrian", "ahmed", "aisha", "alan",
    "albert", "alejandro", "alex", "alexander", "alexandra", "alexei", "ali",
    "alice", "alicia", "alina", "amanda", "amelia", "amir", "amy", "ana",
    "anastasia", "andre", "andrea", "andrei", "andrew", "andy", "angel",
    "angela", "anita", "ann", "anna", "anne", "anthony", "anton", "antonio",
    "aria", "ariana", "arthur", "ashley", "austin", "ava", "barbara", "bella",
    "ben", "benjamin", "betty", "bill", "bob", "boris", "brandon", "brenda",
    "brian", "bruce", "bruno", "carl", "carla", "carlos", "carmen", "carol",
    "caroline", "catherine", "charles", "charlie", "charlotte", "chen",
    "chloe", "chris", "christian", "christina", "christine", "christopher",
    "claire", "clara", "claudia", "daniel", "daniela", "danny", "dave",
    "david", "deborah", "dennis", "diana", "diego", "dmitri", "dmitry",
    "donald", "donna", "dorothy", "dylan", "edward", "elena", "eli",
    "elizabeth", "ella", "emily", "emma", "eric", "erik", "eva", "evan",
    "evelyn", "fatima", "felix", "fernando", "francesca", "francisco",
    "frank", "gabriel", "gabriela", "gary", "george", "grace", "greg",
    "gregory", "hannah", "hans", "harry", "hassan", "helen", "henry",
    "hugo", "ian", "ibrahim", "igor", "irina", "isaac", "isabel",
    "isabella", "ivan", "jack", "jacob", "jake", "james", "jan", "jane",
    "janet", "jason", "javier", "jean", "jeff", "jennifer", "jenny",
    "jeremy", "jessica", "jim", "joan", "joe", "john", "johnny", "jon",
    "jonathan", "jordan", "jorge", "jose", "joseph", "josh", "joshua",
    "juan", "julia", "julian", "julie", "justin", "karen", "karl", "kate",
    "katherine", "kathy", "katie", "kevin", "kim", "kyle", "lara", "larry",
    "laura", "lauren", "lea", "lee", "lena", "leo", "leon", "liam", "lily",
    "linda", "lisa", "lucas", "lucia", "lucy", "luis", "luke", "luna",
    "maria", "marie", "mario", "mark", "marta", "martin", "mary", "mateo",
    "matt", "matthew", "max", "maya", "megan", "mei", "melissa", "mia",
    "michael", "michelle", "miguel", "mike", "mila", "mohamed", "mohammad",
    "mohammed", "monica", "muhammad", "nadia", "nancy", "natalia",
    "natalie", "natasha", "nathan", "nick", "nicole", "nikita", "nikolai",
    "nina", "noah", "nora", "oleg", "olga", "oliver", "olivia", "omar",
    "oscar", "pablo", "pamela", "patricia", "patrick", "paul", "paula",
    "pavel", "pedro", "peter", "philip", "rachel", "rafael", "raj", "ravi",
    "rebecca", "ricardo", "richard", "rita", "robert", "roberto", "robin",
    "roman", "ronald", "rosa", "rose", "ruth", "ryan", "sam", "samantha",
    "samuel", "sandra", "sara", "sarah", "scott", "sean", "sergei",
    "sergey", "sergio", "sharon", "simon", "sofia", "sophia", "sophie",
    "stephanie", "stephen", "steve", "steven", "susan", "tanya", "thomas",
    "tim", "tina", "tom", "tony", "tyler", "valentina", "vera", "victor",
    "victoria", "viktor", "vincent", "vladimir", "wei", "william", "yuki",
    "yusuf", "zoe",
];

#[cfg(test)]
mod tests {
    #[test]
    fn first_names_are_sorted_for_binary_search() {
        assert!(super::FIRST_NAMES.windows(2).all(|w| w[0] < w[1]));
        assert!(super::FIRST_NAMES.iter().all(|n| n.is_ascii()));
    }
}

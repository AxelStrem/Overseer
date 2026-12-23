//! How many wrong passwords are taken before someone has to wait.
//!
//! Three counts are kept. One is of a username from one address, which stops ordinary guessing and
//! leaves everyone at other addresses alone. One is of a username from anywhere, for guesses spread
//! over many addresses; it is ten times higher, since whoever fills it keeps the account's owner
//! out too. The last is of the current password asked for when it is changed: only someone signed
//! in reaches that, so what strangers guess at the way in does not count there.
//!
//! An attempt is counted before its password is hashed, and taken back if it was right. Counted
//! afterwards, any number sent at once would all be let through before the first had failed.
//!
//! A name nobody has is counted like any other, so a refusal does not say which names exist. The
//! counts are in memory alone, and a restart forgets them.

use crate::accounts::LONGEST_USERNAME;
use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::hash::Hash;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};

/// A count lets this many wrong passwords through, and starts over this long after its first.
struct Limit {
    most: u32,
    lasts: Duration,
}

const FROM_ONE_ADDRESS: Limit = Limit { most: 10, lasts: Duration::minutes(15) };
const FROM_ANYWHERE: Limit = Limit { most: 100, lasts: Duration::hours(1) };
const CHANGING: Limit = Limit { most: 10, lasts: Duration::minutes(15) };

/// The most names, or names and addresses, one kind of count is kept for. Anyone can make names
/// up, and each would otherwise stay in memory until its time was over.
const MOST_COUNTED: usize = 10_000;

struct Count {
    began: DateTime<Utc>,
    wrong: u32,
}

struct Counts<K> {
    limit: Limit,
    kept: HashMap<K, Count>,
}

impl<K: Eq + Hash + Clone> Counts<K> {
    fn new(limit: Limit) -> Self {
        Counts { limit, kept: HashMap::new() }
    }

    /// How long until another attempt is taken, if none is now.
    fn wait(&self, key: &K, now: DateTime<Utc>) -> Option<Duration> {
        let count = self.kept.get(key)?;
        let left = count.began + self.limit.lasts - now;
        (count.wrong >= self.limit.most && left > Duration::zero()).then_some(left)
    }

    fn add(&mut self, key: K, now: DateTime<Utc>) {
        let lasts = self.limit.lasts;
        if let Some(count) = self.kept.get_mut(&key).filter(|c| c.began + lasts > now) {
            count.wrong += 1;
            return;
        }
        if self.kept.len() >= MOST_COUNTED {
            self.kept.retain(|_, c| c.began + lasts > now);
        }
        if self.kept.len() >= MOST_COUNTED {
            let oldest = self.kept.iter().min_by_key(|(_, c)| c.began).map(|(k, _)| k.clone());
            if let Some(oldest) = oldest {
                self.kept.remove(&oldest);
            }
        }
        self.kept.insert(key, Count { began: now, wrong: 1 });
    }

    fn take_back(&mut self, key: &K) {
        if let Some(count) = self.kept.get_mut(key) {
            count.wrong = count.wrong.saturating_sub(1);
        }
    }
}

struct Kept {
    from_one_address: Counts<(String, IpAddr)>,
    from_anywhere: Counts<String>,
    changing: Counts<String>,
}

/// The wrong passwords given lately.
pub struct SignInLimit {
    kept: Mutex<Kept>,
}

impl Default for SignInLimit {
    fn default() -> Self {
        SignInLimit {
            kept: Mutex::new(Kept {
                from_one_address: Counts::new(FROM_ONE_ADDRESS),
                from_anywhere: Counts::new(FROM_ANYWHERE),
                changing: Counts::new(CHANGING),
            }),
        }
    }
}

/// A username as it is counted: as `Accounts::sign_in` reads it, and no longer than one that would
/// already be too long to be anyone's, however much was sent.
fn counted(username: &str) -> String {
    username.trim().to_lowercase().chars().take(LONGEST_USERNAME + 1).collect()
}

impl SignInLimit {
    /// How long this username has to wait before it is tried again from this address, if it has to.
    pub fn sign_in_wait(&self, username: &str, from: IpAddr, now: DateTime<Utc>) -> Option<Duration> {
        let name = counted(username);
        let kept = self.kept.lock();
        let anywhere = kept.from_anywhere.wait(&name, now);
        kept.from_one_address.wait(&(name, from), now).max(anywhere)
    }

    /// Count an attempt to sign in, about to be made - or say how long to wait instead, counting
    /// nothing. `sign_in_was_right` takes it back.
    pub fn try_sign_in(&self, username: &str, from: IpAddr, now: DateTime<Utc>) -> Result<(), Duration> {
        let name = counted(username);
        let mut kept = self.kept.lock();
        let anywhere = kept.from_anywhere.wait(&name, now);
        let key = (name.clone(), from);
        if let Some(wait) = kept.from_one_address.wait(&key, now).max(anywhere) {
            return Err(wait);
        }
        kept.from_one_address.add(key, now);
        kept.from_anywhere.add(name, now);
        Ok(())
    }

    /// The password was right: its address starts afresh. The count from anywhere only loses this
    /// attempt, or the owner signing in would hand whoever is guessing another hundred.
    pub fn sign_in_was_right(&self, username: &str, from: IpAddr) {
        let name = counted(username);
        let mut kept = self.kept.lock();
        kept.from_anywhere.take_back(&name);
        kept.from_one_address.kept.remove(&(name, from));
    }

    /// How long this account has to wait before its password can be changed, if it has to.
    pub fn change_wait(&self, username: &str, now: DateTime<Utc>) -> Option<Duration> {
        self.kept.lock().changing.wait(&counted(username), now)
    }

    /// Count an attempt to change a password, as `try_sign_in` counts one to sign in.
    pub fn try_change(&self, username: &str, now: DateTime<Utc>) -> Result<(), Duration> {
        let name = counted(username);
        let mut kept = self.kept.lock();
        if let Some(wait) = kept.changing.wait(&name, now) {
            return Err(wait);
        }
        kept.changing.add(name, now);
        Ok(())
    }

    pub fn change_was_right(&self, username: &str) {
        self.kept.lock().changing.kept.remove(&counted(username));
    }

    /// Forget every count of an account: its password has been set anew by a link.
    pub fn clear(&self, username: &str) {
        let name = counted(username);
        let mut kept = self.kept.lock();
        kept.from_one_address.kept.retain(|(counted, _), _| *counted != name);
        kept.from_anywhere.kept.remove(&name);
        kept.changing.kept.remove(&name);
    }
}

/// The address a request is counted under, from the one its connection came from and the last
/// `X-Forwarded-For` it carries.
///
/// A connection from a public address is the caller's own, and what it says of itself is not
/// asked. One from this machine or a private network is taken for a proxy's, and then the last
/// entry is the address that proxy saw; those before it are whatever the caller sent. With no
/// proxy there, someone on the private network can make the entry up, and is then held back only
/// by the count from anywhere.
///
/// An IPv6 address stands for its /64, all of which one household or machine usually has.
pub fn counted_address(connection: IpAddr, forwarded: Option<&str>) -> IpAddr {
    let address = if crate::link_preview::public(connection) {
        connection
    } else {
        forwarded
            .and_then(|entries| entries.rsplit(',').next())
            .and_then(|entry| address_in(entry.trim()))
            .unwrap_or(connection)
    };
    match address.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & !u128::from(u64::MAX))),
        v4 => v4,
    }
}

/// Some proxies write the port too, `1.2.3.4:5678` or `[::1]:5678`.
fn address_in(entry: &str) -> Option<IpAddr> {
    entry.parse().ok().or_else(|| entry.parse::<SocketAddr>().ok().map(|a| a.ip()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(address: &str) -> IpAddr {
        address.parse().unwrap()
    }

    /// The nth of as many different addresses as a test needs.
    fn nth(n: u32) -> IpAddr {
        IpAddr::V4((0x0800_0000 + n).into())
    }

    #[test]
    fn ten_wrong_passwords_from_an_address_are_let_through_until_their_time_is_over() {
        let limit = SignInLimit::default();
        let now = Utc::now();
        for _ in 0..10 {
            assert_eq!(limit.sign_in_wait("alice", nth(1), now), None);
            limit.try_sign_in("alice", nth(1), now).unwrap();
        }
        let later = now + Duration::minutes(5);
        assert_eq!(limit.sign_in_wait(" Alice ", nth(1), later), Some(Duration::minutes(10)));
        assert_eq!(limit.try_sign_in("alice", nth(1), later), Err(Duration::minutes(10)));
        limit.try_sign_in("alice", nth(2), later).unwrap();
        limit.try_sign_in("bob", nth(1), later).unwrap();
        limit.try_sign_in("alice", nth(1), now + Duration::minutes(15)).unwrap();
    }

    #[test]
    fn a_hundred_from_anywhere_hold_the_name_back_everywhere() {
        let limit = SignInLimit::default();
        let now = Utc::now();
        for n in 0..100 {
            limit.try_sign_in("alice", nth(n), now).unwrap();
        }
        assert_eq!(limit.try_sign_in("alice", nth(500), now), Err(Duration::hours(1)));
        limit.try_sign_in("bob", nth(500), now).unwrap();
        limit.try_change("alice", now).unwrap();
        limit.clear("alice");
        limit.try_sign_in("alice", nth(500), now).unwrap();
    }

    #[test]
    fn what_is_refused_is_not_counted() {
        let limit = SignInLimit::default();
        let now = Utc::now();
        for _ in 0..500 {
            let _ = limit.try_sign_in("alice", nth(1), now);
        }
        limit.try_sign_in("alice", nth(2), now).unwrap();
    }

    #[test]
    fn a_right_password_clears_its_own_address_and_no_other() {
        let limit = SignInLimit::default();
        let now = Utc::now();
        for n in 0..99 {
            limit.try_sign_in("alice", nth(n / 10), now).unwrap();
        }
        // The last address has nine against it, and the name ninety-nine.
        limit.try_sign_in("alice", nth(9), now).unwrap();
        limit.sign_in_was_right("alice", nth(9));
        assert!(limit.sign_in_wait("alice", nth(1), now).is_some());
        limit.try_sign_in("alice", nth(9), now).unwrap();
        assert!(limit.sign_in_wait("alice", nth(9), now).is_some(), "the hundredth from anywhere");
    }

    #[test]
    fn made_up_names_take_only_so_much_room() {
        let limit = SignInLimit::default();
        let now = Utc::now();
        for n in 0..MOST_COUNTED as u32 + 50 {
            let name = format!("{}{}", n, "x".repeat(100));
            limit.try_sign_in(&name, nth(1), now + Duration::milliseconds(n.into())).unwrap();
        }
        let kept = limit.kept.lock();
        assert_eq!(kept.from_anywhere.kept.len(), MOST_COUNTED);
        assert_eq!(kept.from_one_address.kept.len(), MOST_COUNTED);
        assert!(kept.from_anywhere.kept.keys().all(|name| name.len() <= LONGEST_USERNAME + 1));
        assert!(!kept.from_anywhere.kept.keys().any(|name| name.starts_with("0x")), "the oldest goes first");
    }

    #[test]
    fn only_a_proxy_is_asked_whom_a_request_is_from() {
        assert_eq!(counted_address(at("8.8.8.8"), Some("1.1.1.1")), at("8.8.8.8"));
        for proxy in ["127.0.0.1", "172.17.0.1", "100.64.0.3", "::1", "fd00::1", "::ffff:10.0.0.1"] {
            assert_eq!(counted_address(at(proxy), Some("9.9.9.9, 1.1.1.1")), at("1.1.1.1"), "{}", proxy);
        }
        assert_eq!(counted_address(at("127.0.0.1"), Some("1.1.1.1:5678")), at("1.1.1.1"));
        for nothing in [None, Some(""), Some("unknown"), Some("1.1.1.1, ")] {
            assert_eq!(counted_address(at("10.0.0.7"), nothing), at("10.0.0.7"), "{:?}", nothing);
        }
    }

    #[test]
    fn an_ipv6_address_stands_for_its_network() {
        let home = at("2606:4700:1:2::");
        assert_eq!(counted_address(at("2606:4700:1:2:3:4:5:6"), None), home);
        assert_eq!(counted_address(at("127.0.0.1"), Some("[2606:4700:1:2::9]:443")), home);
        assert_eq!(counted_address(at("::ffff:8.8.8.8"), None), at("8.8.8.8"));
    }
}

use super::*;

#[test]
fn a_thread_id_is_main_or_the_pattern_of_the_contract() {
    for good in [
        "main",
        "abcdefgh",
        "0a1b2c3d",
        "a-------",
        "3f2a1b4c-5d6e-4f70-8a9b-0c1d2e3f4a5b",
        &"a".repeat(40),
    ] {
        assert!(is_thread_id(good), "{good} is a thread id");
    }
    for bad in [
        "",
        "Main",
        "abcdefg",
        "-abcdefg",
        "ABCDEFGH",
        "abc_defgh",
        "abc defgh",
        "abcdéfgh",
        &"a".repeat(41),
    ] {
        assert!(!is_thread_id(bad), "{bad:?} is not a thread id");
        assert_eq!(ThreadId::parse(bad), None);
    }
}

#[test]
fn a_fresh_id_passes_the_pattern_and_two_of_one_instant_differ() {
    let a = ThreadId::fresh(1_792_314_300.25, 1);
    let b = ThreadId::fresh(1_792_314_300.25, 2);
    assert!(is_thread_id(a.as_str()), "{a}");
    assert_eq!(a.as_str().len(), 16);
    assert_ne!(a, b);
    assert!(!a.is_main());
    // A clock before the epoch still gives an id.
    assert!(is_thread_id(ThreadId::fresh(-5.0, 0).as_str()));
}

#[test]
fn main_of_a_session_names_no_thread_on_the_wire_and_the_chat_home_always_does() {
    let main = ChatKey::main("t1");
    assert_eq!(main.task(), Some("t1"));
    assert_eq!(main.wire_thread(), None);
    let other = ChatKey::session("t1", ThreadId::parse("abcdefgh").unwrap());
    assert_eq!(other.wire_thread(), Some("abcdefgh"));
    let home = ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::main(),
    };
    assert_eq!(home.task(), None);
    assert_eq!(home.wire_thread(), Some("main"));
    assert_eq!(home.slug(), "home-main");
    assert_eq!(other.slug(), "t1-abcdefgh");
}

#[test]
fn a_conversations_files_are_its_sessions_or_its_own_threads_in_the_chat_home() {
    let thread = ThreadId::parse("abcdefgh").unwrap();
    let session = FileStore::of(&ChatKey::session("t1", thread.clone()));
    // Each thread of a session shares the session's store.
    assert_eq!(session, FileStore::of(&ChatKey::main("t1")));
    assert_eq!(session, FileStore::session("t1"));
    assert_eq!((session.task(), session.thread()), (Some("t1"), None));
    let home = FileStore::of(&ChatKey {
        home: ChatHome::Home,
        thread: thread.clone(),
    });
    assert_eq!(home, FileStore::Thread(thread.clone()));
    assert_eq!((home.task(), home.thread()), (None, Some(&thread)));
    // A thread of the chat home and a thread of a session with the same id share no store.
    assert_ne!(home, session);
    let other = FileStore::of(&ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::main(),
    });
    assert_ne!(home, other, "each thread of the chat home has its own");
}

#[test]
fn a_question_chat_names_its_chat_by_about_and_never_a_task() {
    let chat = ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse("c4a1d0e9b8f70004").unwrap(),
    };
    let question = ChatKey::about(&chat, ThreadId::parse("abcdefgh").unwrap());
    assert_eq!(question.home, ChatHome::about(&chat));
    assert_eq!(question.home.about_chat(), Some(&chat));
    assert_eq!(question.task(), None);
    assert_eq!(question.wire_thread(), Some("abcdefgh"));
    assert_eq!(
        question.home.wire(),
        [("about", "c4a1d0e9b8f70004".to_string())]
    );
    assert_eq!(question.slug(), "about-home-c4a1d0e9b8f70004-abcdefgh");
    // The other homes name no `about`, and a session names its task.
    assert_eq!(ChatHome::Home.wire(), []);
    assert_eq!(
        ChatHome::Session("t1".into()).wire(),
        [("task", "t1".to_string())]
    );
    assert_eq!(ChatHome::Home.about_chat(), None);
    // A question chat about a chat with the same thread id is a different conversation.
    let same = ChatKey::about(&chat, chat.thread.clone());
    assert_ne!(same, chat);
    assert_ne!(same.home, chat.home);
}

#[test]
fn a_question_chat_has_no_store_of_its_own_and_reads_its_chats() {
    let chat = ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse("c4a1d0e9b8f70004").unwrap(),
    };
    let question = ChatKey::about(&chat, ThreadId::parse("abcdefgh").unwrap());
    assert_eq!(FileStore::of(&question), FileStore::of(&chat));
    assert_eq!(
        FileStore::of(&question).thread().map(ThreadId::as_str),
        Some("c4a1d0e9b8f70004")
    );
}

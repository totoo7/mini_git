use solution::*;

#[test]
    fn test_init() {
        let repo: Repository = Repository::init("main");

        assert_eq!(
            repo.current_branch().name,
            BranchName("main".to_string())
        );

        assert_eq!(
            repo.branch("main"),
            Some(repo.current_branch())
        );
    }

    #[test]
    fn test_new_branch() {
        let mut repo: Repository = Repository::init("main");

        let new_branch: BranchName = repo.new_branch("develop").unwrap();

        assert_eq!(new_branch, BranchName("develop".to_string()));

        assert_eq!(
            repo.branch("develop").unwrap().head,
            repo.current_branch().head
        );

        assert_eq!(
            repo.current_branch().name,
            BranchName("main".to_string())
        );
    }

    #[test]
    fn test_duplicate_branch() {
        let mut repo: Repository = Repository::init("main");

        assert!(repo.new_branch("main").is_err());
    }
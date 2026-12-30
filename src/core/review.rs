use serde::Deserialize;

/// One entry of GitHub's list of reviews on a pull request, oldest first.
#[derive(Debug, Deserialize)]
pub struct Review {
    author_association: String,
    state: String,
    commit_id: Option<String>,
}

/// The owner's last verdict is an approval of exactly this commit.
pub fn owner_approved(reviews: &[Review], commit: &str) -> bool {
    reviews
        .iter()
        .rfind(|review| review.author_association == "OWNER" && review.state != "COMMENTED")
        .is_some_and(|review| review.state == "APPROVED" && review.commit_id.as_deref() == Some(commit))
}

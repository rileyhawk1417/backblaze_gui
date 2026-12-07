//! Bucket family — create / list / update / delete.
//!
//! Kept OUT of the MVP surface on purpose but IN the client (scope decision
//! 2026-11-30): exposure is an `AppCapabilities` gate upstream, not a code
//! cut. All four ride `post_json`, so auto-reauth + 429/503 retry apply.

use crate::error::B2Error;
use crate::session::B2Session;
use crate::types::buckets::{
    BucketInfo, CreateBucketRequest, DeleteBucketRequest, LifecycleRule, ListBucketsRequest,
    ListBucketsResponse, UpdateBucketRequest,
};

impl B2Session {
    /// `b2_create_bucket`. `bucket_type` is "allPrivate" | "allPublic".
    pub async fn create_bucket(
        &self,
        bucket_name: &str,
        bucket_type: &str,
    ) -> Result<BucketInfo, B2Error> {
        let body = CreateBucketRequest {
            account_id: self.account_id().await,
            bucket_name: bucket_name.to_owned(),
            bucket_type: bucket_type.to_owned(),
        };
        self.post_json("b2_create_bucket", &body).await
    }

    /// `b2_list_buckets` — pass `None` for every bucket, or a list of types
    /// ("allPrivate", "allPublic", "snapshot") to filter.
    pub async fn list_buckets(
        &self,
        bucket_types: Option<Vec<String>>,
    ) -> Result<ListBucketsResponse, B2Error> {
        let body = ListBucketsRequest {
            account_id: self.account_id().await,
            bucket_id: None,
            bucket_types,
            start_bucket_name: None,
        };
        self.post_json("b2_list_buckets", &body).await
    }

    /// One bucket by id, full shape, via `b2_list_buckets` with the
    /// `bucketId` filter, unwrapped (LIVE FINDING 2026-12-08: B2 RETIRED
    /// `b2_get_bucket` — it answers 404 `not_found` on every route with a
    /// valid id, and its docs page is gone; the list call with the id
    /// filter carries the same full 12-field bucket shape, live-verified).
    /// This is how the recycle-bin feature observes the trash rule,
    /// including rules managed elsewhere, e.g. in the web console.
    pub async fn get_bucket(&self, bucket_id: &str) -> Result<BucketInfo, B2Error> {
        let body = ListBucketsRequest {
            account_id: self.account_id().await,
            bucket_id: Some(bucket_id.to_owned()),
            bucket_types: None,
            start_bucket_name: None,
        };
        let res: ListBucketsResponse = self.post_json("b2_list_buckets", &body).await?;
        res.buckets.into_iter().next().ok_or_else(|| B2Error::B2 {
            status: 404,
            code: "not_found".into(),
            message: format!("bucket {bucket_id} is not visible to this application key"),
            retry_after: None,
        })
    }

    /// `b2_update_bucket` — set the lifecycle rules. `[]` (an empty vec)
    /// clears every rule — the wire difference between "absent" (leave
    /// alone) and "present and empty" is carried by the serde skip; we
    /// always send a present array. Only lifecycle rides here; the v0
    /// `bucket_type` flip stays on `update_bucket`.
    pub async fn update_bucket_lifecycle(
        &self,
        bucket_id: &str,
        rules: Vec<LifecycleRule>,
    ) -> Result<BucketInfo, B2Error> {
        let body = UpdateBucketRequest {
            account_id: self.account_id().await,
            bucket_id: bucket_id.to_owned(),
            bucket_type: None,
            lifecycle_rules: Some(rules),
        };
        self.post_json("b2_update_bucket", &body).await
    }

    /// `b2_update_bucket` — v0 changes only `bucket_type`. The rest of the
    /// mutable surface (bucketInfo, CORS, SSE defaults) waits for
    /// the features that need it (grow-then-split).
    pub async fn update_bucket(
        &self,
        bucket_id: &str,
        bucket_type: &str,
    ) -> Result<BucketInfo, B2Error> {
        let body = UpdateBucketRequest {
            account_id: self.account_id().await,
            bucket_id: bucket_id.to_owned(),
            bucket_type: Some(bucket_type.to_owned()),
            lifecycle_rules: None,
        };
        self.post_json("b2_update_bucket", &body).await
    }

    /// `b2_delete_bucket` — only an EMPTY bucket deletes.
    pub async fn delete_bucket(&self, bucket_id: &str) -> Result<BucketInfo, B2Error> {
        let body = DeleteBucketRequest {
            account_id: self.account_id().await,
            bucket_id: bucket_id.to_owned(),
        };
        self.post_json("b2_delete_bucket", &body).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::buckets::ListBucketsResponse;

    /// T028 slice 1: the trash feature reads bucket lifecycle rules — the
    /// decode must be TYPED (the harness-era opaque Value would have left
    /// the rule write path verifying nothing). Wire fixture from the
    /// b2_get_bucket/list docs shape, camelCase throughout.
    #[test]
    fn bucket_with_lifecycle_rules_decodes_typed() {
        let json = r#"{
            "accountId": "a", "bucketId": "b1", "bucketName": "n1",
            "bucketType": "allPrivate", "bucketInfo": {}, "corsRules": [],
            "defaultServerSideEncryption": {
                "isClientAuthorizedToRead": true,
                "value": {"mode": "none", "algorithm": null} },
            "fileLockConfiguration": {
                "isClientAuthorizedToRead": true,
                "value": {"isFileLockEnabled": false,
                          "defaultRetention": {"mode": null, "period": null}} },
            "lifecycleRules": [ {
                "fileNamePrefix": "trash/",
                "daysFromUploadingToHiding": 1,
                "daysFromHidingToDeleting": 7
            } ],
            "replicationConfiguration": {"isClientAuthorizedToRead": true, "value": null},
            "options": ["s3"], "revision": 3
        }"#;
        let info: BucketInfo = serde_json::from_str(json).expect("bucket shape");
        let rules = info.lifecycle_rules.expect("typed rules");
        assert_eq!(rules.len(), 1);
        assert_eq!(
            rules[0],
            LifecycleRule {
                file_name_prefix: "trash/".into(),
                days_from_uploading_to_hiding: 1,
                days_from_hiding_to_deleting: 7,
            }
        );
        // Docs-shape extras per rule (serverSideEncryption) decode away.
        let json_extra = json.replace(
            "\"daysFromHidingToDeleting\": 7",
            "\"daysFromHidingToDeleting\": 7, \"serverSideEncryption\": null",
        );
        let info: BucketInfo = serde_json::from_str(&json_extra).expect("extra fields");
        assert_eq!(info.lifecycle_rules.unwrap()[0], rules[0]);
    }

    /// The lifecycle write always sends a PRESENT rules array (so an empty
    /// vec clears on the wire), the skip never leaks a null lifecycle, and
    /// the one-bucket read rides `b2_list_buckets` with the `bucketId`
    /// filter (b2_get_bucket retired on the wire — live-finding).
    #[test]
    fn lifecycle_update_writes_present_array_even_when_empty() {
        use crate::types::buckets::{ListBucketsRequest, UpdateBucketRequest};
        let req = ListBucketsRequest {
            account_id: "a".into(),
            bucket_id: Some("b1".into()),
            bucket_types: None,
            start_bucket_name: None,
        };
        let body = serde_json::to_value(&req).expect("one-bucket list encodes");
        assert_eq!(body["bucketId"], "b1");
        assert!(body.get("bucketTypes").is_none());

        let req = ListBucketsRequest {
            account_id: "a".into(),
            bucket_id: None,
            bucket_types: Some(vec!["allPrivate".into()]),
            start_bucket_name: None,
        };
        let body = serde_json::to_value(&req).expect("plain list encodes");
        assert!(
            body.get("bucketId").is_none(),
            "none-filter stays off the wire"
        );

        let req = UpdateBucketRequest {
            account_id: "a".into(),
            bucket_id: "b1".into(),
            bucket_type: None,
            lifecycle_rules: Some(vec![]),
        };
        let body = serde_json::to_value(&req).expect("clear encodes");
        assert_eq!(body["lifecycleRules"], serde_json::json!([]));
        assert!(body.get("bucketType").is_none(), "v0 field stays out");

        let req = UpdateBucketRequest {
            account_id: "a".into(),
            bucket_id: "b1".into(),
            bucket_type: Some("allPrivate".into()),
            lifecycle_rules: Some(vec![LifecycleRule::trash(7)]),
        };
        let body = serde_json::to_value(&req).expect("rule encodes");
        assert_eq!(body["lifecycleRules"][0]["fileNamePrefix"], "trash/");
        assert_eq!(body["lifecycleRules"][0]["daysFromUploadingToHiding"], 1);
        assert_eq!(body["lifecycleRules"][0]["daysFromHidingToDeleting"], 7);
    }

    /// The wire list response is `{buckets: [...], nextBucketId}` — the
    /// harness aliased this to BucketInfo, which cannot decode it.
    #[test]
    fn list_buckets_shape_decodes() {
        let json = r#"{
            "buckets": [ {
                "accountId": "a", "bucketId": "b1", "bucketName": "n1",
                "bucketType": "allPrivate", "bucketInfo": {}, "corsRules": [],
                "defaultServerSideEncryption": {
                    "isClientAuthorizedToRead": true,
                    "value": {"mode": "none", "algorithm": null} },
                "fileLockConfiguration": {
                    "isClientAuthorizedToRead": true,
                    "value": {"isFileLockEnabled": false,
                              "defaultRetention": {"mode": null, "period": null}} },
                "lifecycleRules": null, "options": ["s3"],
                "replicationConfiguration": {
                    "isClientAuthorizedToRead": true, "value": null },
                "revision": 3
            } ],
            "nextBucketId": null }"#;
        let res: ListBucketsResponse = serde_json::from_str(json).expect("list shape");
        assert_eq!(res.buckets.len(), 1);
        assert_eq!(res.buckets[0].bucket_name, "n1");
        assert_eq!(res.buckets[0].bucket_type, "allPrivate");
        let lock_value = res.buckets[0]
            .file_lock_configuration
            .value
            .as_ref()
            .expect("nested fileLockConfiguration.value");
        assert!(!lock_value.is_file_lock_enabled);
    }
}

//! Bucket family — create / list / update / delete.
//!
//! Kept OUT of the MVP surface on purpose but IN the client (scope decision
//! 2026-11-30): exposure is an `AppCapabilities` gate upstream, not a code
//! cut. All four ride `post_json`, so auto-reauth + 429/503 retry apply.

use crate::error::B2Error;
use crate::session::B2Session;
use crate::types::buckets::{
    BucketInfo, CreateBucketRequest, DeleteBucketRequest, ListBucketsRequest, ListBucketsResponse,
    UpdateBucketRequest,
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
            bucket_types,
            start_bucket_name: None,
        };
        self.post_json("b2_list_buckets", &body).await
    }

    /// `b2_update_bucket` — v0 changes only `bucket_type`. The rest of the
    /// mutable surface (bucketInfo, lifecycle, CORS, SSE defaults) waits for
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
    use crate::types::buckets::ListBucketsResponse;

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

-- Run once inside an IMMEDIATE transaction after validating the v1 database and owner.
-- NULL keeps existing tasks on their original single-model path.
ALTER TABLE tasks ADD COLUMN review_json TEXT
    CHECK (review_json IS NULL OR (
        json_valid(review_json) AND json_type(review_json)='object'
        AND json_extract(review_json,'$.spec.key.owner_id') IS owner_id
        AND json_extract(review_json,'$.spec.key.space_id') IS space_id
        AND json_extract(review_json,'$.spec.key.task_id') IS task_id
        AND json_extract(review_json,'$.spec.acceptance_revision') IS acceptance_revision
        AND json_type(review_json,'$.round') IS 'integer'
        AND json_extract(review_json,'$.round') >= 1
    ));
ALTER TABLE tasks ADD COLUMN budget_json TEXT
    CHECK (budget_json IS NULL OR (
        root_space_id=space_id AND root_task_id=task_id
        AND json_valid(budget_json) AND json_type(budget_json)='object'
        AND json_type(budget_json,'$.attempts') IS 'object'
    ));
PRAGMA user_version = 2;

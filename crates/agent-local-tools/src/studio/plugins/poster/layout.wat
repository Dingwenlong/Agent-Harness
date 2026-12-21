(module
  ;; One scalar in, one scalar out. Reserve both horizontal margins.
  (func (export "layout") (param $chars i32) (result i32)
    (local $size i32)
    (local.set $size (i32.div_u (i32.const 672) (local.get $chars)))
    (select (i32.const 96) (local.get $size)
      (i32.gt_u (local.get $size) (i32.const 96)))))
